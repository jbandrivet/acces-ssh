//! Assistant administrateur d'Accès SSH, lancé par pkexec.
//!
//!   desactiver  arrête SSH et coupe les connexions en cours
//!   local       SSH ouvert aux seuls appareils du même réseau
//!   distant     SSH ouvert partout, avec une clé seulement
//!   appliquer   remet le filtre en place (démarrage, changement de réseau)
//!   retirer     enlève tout ce que le logiciel a posé (désinstallation)

use std::fs;
use std::io::Write;
use std::net::IpAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{exit, Command, Stdio};

const DOSSIER: &str = "/etc/acces-ssh";
const MODE: &str = "/etc/acces-ssh/mode";
const REGLAGE_SSHD: &str = "/etc/ssh/sshd_config.d/01-acces-ssh.conf";
const TABLE: &str = "acces_ssh";

type Res = Result<(), String>;

extern "C" {
    fn umask(masque: u32) -> u32;
}

fn lancer(cmd: &str, args: &[&str]) -> Res {
    let s = Command::new(cmd).args(args).stdin(Stdio::null()).output().map_err(|e| format!("{cmd} : {e}"))?;
    if s.status.success() {
        Ok(())
    } else {
        Err(format!("{cmd} {} : {}", args.join(" "), String::from_utf8_lossy(&s.stderr).trim()))
    }
}

fn sortie(cmd: &str, args: &[&str]) -> Result<String, String> {
    let s = Command::new(cmd).args(args).stdin(Stdio::null()).output().map_err(|e| format!("{cmd} : {e}"))?;
    if s.status.success() {
        Ok(String::from_utf8_lossy(&s.stdout).into_owned())
    } else {
        Err(format!("{cmd} : {}", String::from_utf8_lossy(&s.stderr).trim()))
    }
}

fn ecrire_mode(mode: &str) -> Res {
    fs::create_dir_all(DOSSIER).map_err(|e| format!("{DOSSIER} : {e}"))?;
    let tmp = format!("{MODE}.nouveau");
    fs::write(&tmp, format!("{mode}\n")).map_err(|e| format!("{tmp} : {e}"))?;
    fs::rename(&tmp, MODE).map_err(|e| format!("{MODE} : {e}"))
}

/// Réseaux auxquels l'ordinateur est directement relié, lus dans `ip -o addr show`.
fn reseaux_locaux(texte: &str) -> Vec<String> {
    let mut r = Vec::new();
    for ligne in texte.lines() {
        let mots: Vec<&str> = ligne.split_whitespace().collect();
        let Some(i) = mots.iter().position(|m| *m == "inet" || *m == "inet6") else { continue };
        let Some((ip, masque)) = mots.get(i + 1).and_then(|a| a.split_once('/')) else { continue };
        let (Ok(ip), Ok(masque)) = (ip.parse::<IpAddr>(), masque.parse::<u32>()) else { continue };
        let reseau = match ip {
            // Un masque trop large laisserait passer une bonne partie d'Internet
            IpAddr::V4(a) if !a.is_loopback() && (8..=31).contains(&masque) => {
                let m = u32::MAX << (32 - masque);
                format!("ip saddr {}/{masque}", std::net::Ipv4Addr::from(u32::from(a) & m))
            }
            IpAddr::V6(a) if !a.is_loopback() && (48..=127).contains(&masque) => {
                let m = u128::MAX << (128 - masque);
                format!("ip6 saddr {}/{masque}", std::net::Ipv6Addr::from(u128::from(a) & m))
            }
            _ => continue,
        };
        if !r.contains(&reseau) {
            r.push(reseau);
        }
    }
    r
}

/// Port(s) sur lesquels SSH écoute.
fn ports() -> String {
    let p: Vec<String> = sortie("/usr/sbin/sshd", &["-T"])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.strip_prefix("port "))
        .filter(|p| p.parse::<u16>().is_ok())
        .map(String::from)
        .collect();
    if p.is_empty() { "22".into() } else { p.join(", ") }
}

fn regles(reseaux: &[String], ports: &str) -> String {
    let mut t = format!(
        "table inet {TABLE} {{}}\ndelete table inet {TABLE}\ntable inet {TABLE} {{\n  chain entree {{\n    type filter hook input priority -10; policy accept;\n    tcp dport {{ {ports} }} jump ssh\n  }}\n  chain ssh {{\n    iif lo accept\n    ip6 saddr fe80::/10 accept\n"
    );
    for r in reseaux {
        t.push_str(&format!("    {r} accept\n"));
    }
    t.push_str("    drop\n  }\n}\n");
    t
}

fn nft(texte: &str) -> Res {
    let mut p = Command::new("/usr/sbin/nft")
        .args(["-f", "-"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("nft : {e}"))?;
    p.stdin.take().unwrap().write_all(texte.as_bytes()).map_err(|e| format!("nft : {e}"))?;
    let s = p.wait_with_output().map_err(|e| format!("nft : {e}"))?;
    if s.status.success() { Ok(()) } else { Err(format!("nft : {}", String::from_utf8_lossy(&s.stderr).trim())) }
}

fn poser_filtre() -> Res {
    let adresses = sortie("/usr/sbin/ip", &["-o", "addr", "show"])?;
    nft(&regles(&reseaux_locaux(&adresses), &ports()))
}

fn enlever_filtre() -> Res {
    nft(&format!("table inet {TABLE} {{}}\ndelete table inet {TABLE}\n"))
}

fn verifier_sshd() -> Res {
    // Ce dossier n'existe plus quand SSH est arrêté, et le contrôle le demande
    // (avec ces droits exacts, sinon SSH refuse de démarrer)
    let _ = fs::create_dir_all("/run/sshd");
    let _ = fs::set_permissions("/run/sshd", fs::Permissions::from_mode(0o755));
    lancer("/usr/sbin/sshd", &["-t"])
}

/// Clé obligatoire en accès distant : sans mot de passe à deviner, inutile d'essayer.
fn regler_cle_obligatoire(oui: bool) -> Res {
    if oui {
        let t = "# Posé par Accès SSH : accès distant, clé obligatoire\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nPermitRootLogin no\n";
        fs::write(REGLAGE_SSHD, t).map_err(|e| format!("{REGLAGE_SSHD} : {e}"))?;
    } else if Path::new(REGLAGE_SSHD).exists() {
        fs::remove_file(REGLAGE_SSHD).map_err(|e| format!("{REGLAGE_SSHD} : {e}"))?;
    }
    verifier_sshd()?;
    if oui {
        // Réglage ignoré si sshd_config ne lit pas sshd_config.d : ne surtout pas ouvrir
        let t = sortie("/usr/sbin/sshd", &["-T"])?;
        for voulu in ["passwordauthentication no", "kbdinteractiveauthentication no"] {
            if !t.lines().any(|l| l == voulu) {
                return Err("la clé obligatoire n'est pas prise en compte par SSH : /etc/ssh/sshd_config doit contenir la ligne « Include /etc/ssh/sshd_config.d/*.conf » au début".into());
            }
        }
    }
    Ok(())
}

fn ouvrir_ufw() -> Res {
    let actif = sortie("/usr/sbin/ufw", &["status"]).map(|t| t.contains("22/tcp") || !t.contains("Status: active")).unwrap_or(true);
    if actif { Ok(()) } else { lancer("/usr/sbin/ufw", &["allow", "22/tcp"]) }
}

/// Ubuntu depuis 22.10 : ssh.socket et ssh.service marchent ensemble.
/// Ubuntu 22.04, Mint 21, Debian : c'est l'un ou l'autre.
fn socket_avec_service() -> bool {
    sortie("/usr/bin/systemctl", &["cat", "ssh.socket"]).map(|t| t.lines().any(|l| l.trim() == "RequiredBy=ssh.service")).unwrap_or(false)
}

fn demarrer_ssh() -> Res {
    ouvrir_ufw()?;
    if socket_avec_service() {
        // ssh.service entraîne ssh.socket ; l'inverse est refusé si SSH tourne déjà
        lancer("/usr/bin/systemctl", &["enable", "ssh.socket", "ssh.service"])?;
    } else {
        // Ailleurs les deux se gênent (port 22 déjà pris) : le service seul
        let _ = lancer("/usr/bin/systemctl", &["disable", "--now", "ssh.socket"]);
        lancer("/usr/bin/systemctl", &["enable", "ssh.service"])?;
    }
    if lancer("/usr/bin/systemctl", &["is-active", "--quiet", "ssh.service"]).is_err() {
        lancer("/usr/bin/systemctl", &["start", "ssh.service"])?;
    }
    lancer("/usr/bin/systemctl", &["reload", "ssh.service"])
}

fn arreter_ssh() -> Res {
    lancer("/usr/bin/systemctl", &["disable", "--now", "ssh.service", "ssh.socket"])?;
    // Les connexions déjà ouvertes survivent à l'arrêt du service : on les coupe
    // (« sshd » avant OpenSSH 9.8). Celles des conteneurs ne sont pas concernées.
    let moi = std::process::id().to_string();
    for nom in ["sshd-session", "sshd-auth", "sshd"] {
        let _ = Command::new("/usr/bin/pkill").args(["--ns", &moi, "--nslist", "pid", "-x", nom]).status();
    }
    Ok(())
}

fn faire(action: &str) -> Res {
    match action {
        "desactiver" => {
            ecrire_mode("desactive")?;
            arreter_ssh()?;
            regler_cle_obligatoire(false)?;
            enlever_filtre()
        }
        // Le filtre d'abord, l'ouverture ensuite
        "local" => {
            poser_filtre()?;
            ecrire_mode("local")?;
            regler_cle_obligatoire(false)?;
            demarrer_ssh()
        }
        // La clé obligatoire est prise en compte avant d'ouvrir à tous
        "distant" => {
            if let Err(e) = regler_cle_obligatoire(true) {
                let _ = fs::remove_file(REGLAGE_SSHD);
                return Err(e);
            }
            demarrer_ssh()?;
            enlever_filtre()?;
            ecrire_mode("distant")
        }
        "appliquer" => match fs::read_to_string(MODE).unwrap_or_default().trim() {
            "local" => poser_filtre(),
            _ => Ok(()),
        },
        "retirer" => {
            let _ = enlever_filtre();
            let _ = fs::remove_file(REGLAGE_SSHD);
            let _ = fs::remove_dir_all(DOSSIER);
            Ok(())
        }
        _ => Err("usage : acces-ssh-aide desactiver | local | distant | appliquer | retirer".into()),
    }
}

fn main() {
    // pkexec garde le masque de la session (002 sur Ubuntu) : trop large pour /etc et /run/sshd
    unsafe { umask(0o022) };
    std::env::set_var("LC_ALL", "C");
    std::env::set_var("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 1 {
        eprintln!("une seule action attendue");
        exit(2);
    }
    if let Err(e) = faire(&args[0]) {
        eprintln!("{e}");
        exit(1);
    }
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn lit_les_reseaux() {
        let t = "1: lo    inet 127.0.0.1/8 scope host lo\n1: lo    inet6 ::1/128 scope host\n\
                 3: wlp2s0    inet 198.51.100.20/24 brd 198.51.100.255 scope global dynamic wlp2s0\n\
                 3: wlp2s0    inet6 2001:db8:1:2::5/128 scope global\n\
                 3: wlp2s0    inet6 2001:db8:1:2:a:b:c:d/64 scope global\n\
                 3: wlp2s0    inet6 2001:db8:1:2:1:2:3:4/64 scope global\n\
                 4: x    inet 5.6.7.8/0 scope global x\n5: tun0    inet 10.1.0.2 peer 10.1.0.1/32 scope global tun0\n";
        assert_eq!(reseaux_locaux(t), vec!["ip saddr 198.51.100.0/24", "ip6 saddr 2001:db8:1:2::/64"]);
    }

    #[test]
    fn refuse_le_reste() {
        let r = regles(&["ip saddr 198.51.100.0/24".into()], "22");
        assert!(r.trim_end().ends_with("drop\n  }\n}"));
    }
}
