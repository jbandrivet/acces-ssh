//! Accès SSH : autoriser ou non la connexion à cet ordinateur,
//! depuis le réseau local seulement ou aussi à distance.

mod theme;

use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke, StrokeKind, Ui};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;
use theme::{bouton, degrade, police, police_gras, BORD, BRUN_FONCE, FOND, FOND2, GRIS, ROUGE, SEL, TEXTE, VERT};

const NOM: &str = "Accès SSH";
const APP: &str = "acces-ssh";
const AIDE: &str = "/usr/libexec/acces-ssh/aide";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Desactive,
    Local,
    Distant,
}

impl Mode {
    const TOUS: [Mode; 3] = [Mode::Desactive, Mode::Local, Mode::Distant];

    fn action(self) -> &'static str {
        match self {
            Mode::Desactive => "desactiver",
            Mode::Local => "local",
            Mode::Distant => "distant",
        }
    }
    fn titre(self) -> &'static str {
        match self {
            Mode::Desactive => "Désactivé",
            Mode::Local => "Réseau local seulement",
            Mode::Distant => "Accès distant",
        }
    }
    fn detail(self) -> &'static str {
        match self {
            Mode::Desactive => "Personne ne peut se connecter à cet ordinateur.",
            Mode::Local => "Seuls les appareils du même réseau (même Wi-Fi) le peuvent.",
            Mode::Distant => "Aussi depuis Internet, avec une clé : mot de passe refusé.",
        }
    }
}

#[derive(Clone, Default)]
struct Situation {
    actif: bool,
    /// Réglage posé par ce logiciel ; rien tant qu'il n'a pas servi
    mode: Option<Mode>,
    connexions: usize,
    adresse: Option<String>,
    cles: usize,
}

impl Situation {
    /// Choix à cocher ; rien si SSH est ouvert sans être passé par ce logiciel.
    fn choix(&self) -> Option<Mode> {
        if self.actif { self.mode.filter(|m| *m != Mode::Desactive) } else { Some(Mode::Desactive) }
    }
}

fn sortie(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd).args(args).env("LC_ALL", "C").output().map(|s| String::from_utf8_lossy(&s.stdout).into_owned()).unwrap_or_default()
}

fn lire_situation() -> Situation {
    let actif = sortie("systemctl", &["is-active", "ssh.socket", "ssh.service"]).lines().any(|l| l == "active");
    let mode = match std::fs::read_to_string("/etc/acces-ssh/mode").unwrap_or_default().trim() {
        "desactive" => Some(Mode::Desactive),
        "local" => Some(Mode::Local),
        "distant" => Some(Mode::Distant),
        _ => None,
    };
    let connexions = sortie("ss", &["-Htn", "state", "established", "( sport = :22 )"]).lines().count();
    // Adresse utilisée pour sortir : celle du Wi-Fi ou du câble (aucun envoi, simple lecture de la route)
    let route = sortie("ip", &["-4", "route", "get", "192.0.2.1"]);
    let mots: Vec<&str> = route.split_whitespace().collect();
    let adresse = mots.iter().position(|m| *m == "src").and_then(|i| mots.get(i + 1)).map(|a| a.to_string());
    let cles = std::env::var("HOME")
        .ok()
        .and_then(|h| std::fs::read_to_string(format!("{h}/.ssh/authorized_keys")).ok())
        .map(|t| t.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')).count())
        .unwrap_or(0);
    Situation { actif, mode, connexions, adresse, cles }
}

enum Fin {
    Fait,
    Annule,
    Echec(String),
}

fn appliquer(mode: Mode) -> Fin {
    match Command::new("pkexec").args([AIDE, mode.action()]).output() {
        Ok(s) if s.status.success() => Fin::Fait,
        Ok(s) if s.status.code() == Some(126) => Fin::Annule,
        Ok(s) if s.status.code() == Some(127) => Fin::Echec("mot de passe non accepté".into()),
        Ok(s) => Fin::Echec(String::from_utf8_lossy(&s.stderr).trim().to_string()),
        Err(e) => Fin::Echec(e.to_string()),
    }
}

struct Appli {
    situation: Situation,
    choix: Option<Mode>,
    lecture: Receiver<Situation>,
    travail: Option<(Mode, Receiver<Fin>)>,
    message: Option<(String, Color32)>,
    utilisateur: String,
}

impl Appli {
    fn nouveau(cc: &eframe::CreationContext) -> Self {
        theme::installer(&cc.egui_ctx);
        let (tx, lecture) = channel();
        let ctx = cc.egui_ctx.clone();
        std::thread::spawn(move || loop {
            if tx.send(lire_situation()).is_err() {
                break;
            }
            ctx.request_repaint();
            std::thread::sleep(Duration::from_secs(2));
        });
        let situation = lire_situation();
        Appli {
            choix: situation.choix(),
            situation,
            lecture,
            travail: None,
            message: None,
            utilisateur: std::env::var("USER").unwrap_or_default(),
        }
    }

    fn recevoir(&mut self) {
        while let Ok(s) = self.lecture.try_recv() {
            // La case suit l'état réel, sauf si un autre choix est en attente
            if self.travail.is_none() && self.choix == self.situation.choix() {
                self.choix = s.choix();
            }
            self.situation = s;
        }
        let Some(fin) = self.travail.as_ref().and_then(|(_, r)| r.try_recv().ok()) else { return };
        self.travail = None;
        self.situation = lire_situation();
        self.message = Some(match fin {
            Fin::Fait => ("C'est fait.".into(), VERT),
            Fin::Annule => ("Annulé : rien n'a changé.".into(), GRIS),
            Fin::Echec(e) => (format!("Échec : {e}"), ROUGE),
        });
        self.choix = self.situation.choix();
    }

    fn bandeau(&self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
        let p = ui.painter();
        degrade(p, rect, Color32::from_rgb(0x8A, 0x66, 0x45), BRUN_FONCE, 0);
        let (texte, couleur) = match (self.situation.actif, self.situation.choix()) {
            (false, _) => ("Accès désactivé", Color32::from_rgb(0xB8, 0xB0, 0xA6)),
            (true, Some(Mode::Local)) => ("Accès ouvert au réseau local", Color32::from_rgb(0x8A, 0xE2, 0x34)),
            (true, Some(Mode::Distant)) => ("Accès ouvert à distance", Color32::from_rgb(0xFC, 0xAF, 0x3E)),
            (true, _) => ("Accès ouvert, sans limite posée", Color32::from_rgb(0xFC, 0xAF, 0x3E)),
        };
        let c = pos2(rect.left() + 30.0, rect.center().y);
        p.circle_filled(c, 10.0, couleur);
        p.circle_stroke(c, 10.0, Stroke::new(1.5, Color32::from_rgba_unmultiplied(0, 0, 0, 90)));
        p.text(pos2(rect.left() + 54.0, rect.center().y - 10.0), egui::Align2::LEFT_CENTER, texte, police_gras(16.0), Color32::WHITE);
        let n = match self.situation.connexions {
            0 => "Personne n'est connecté en ce moment".to_string(),
            1 => "1 connexion en cours".to_string(),
            n => format!("{n} connexions en cours"),
        };
        p.text(pos2(rect.left() + 54.0, rect.center().y + 12.0), egui::Align2::LEFT_CENTER, n, police(12.0), Color32::from_rgb(0xF0, 0xE6, 0xDA));
    }

    fn ligne(&mut self, ui: &mut Ui, m: Mode) {
        let libre = self.travail.is_none();
        let (rect, rep) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), if libre { Sense::click() } else { Sense::hover() });
        let coche = self.choix == Some(m);
        let p = ui.painter();
        let (fond, bord) = if coche {
            (Color32::from_rgb(0xFD, 0xF0, 0xE2), SEL)
        } else if rep.hovered() && libre {
            (Color32::WHITE, Color32::from_rgb(0xB8, 0x8A, 0x5C))
        } else {
            (Color32::from_rgb(0xFB, 0xFA, 0xF8), BORD)
        };
        p.rect_filled(rect, CornerRadius::same(4), fond);
        p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(if coche { 1.5 } else { 1.0 }, bord), StrokeKind::Inside);
        let c = pos2(rect.left() + 22.0, rect.center().y);
        p.circle_filled(c, 7.5, Color32::WHITE);
        p.circle_stroke(c, 7.5, Stroke::new(1.2, Color32::from_rgb(0x8B, 0x6A, 0x48)));
        if coche {
            p.circle_filled(c, 4.0, SEL);
        }
        p.text(pos2(rect.left() + 42.0, rect.center().y - 10.0), egui::Align2::LEFT_CENTER, m.titre(), police_gras(13.5), TEXTE);
        p.text(pos2(rect.left() + 42.0, rect.center().y + 11.0), egui::Align2::LEFT_CENTER, m.detail(), police(12.0), GRIS);
        if rep.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.choix = Some(m);
            self.message = None;
        }
    }

    fn conseils(&self, ui: &mut Ui) {
        let petit = |t: String, c: Color32| RichText::new(t).font(police(12.0)).color(c);
        match self.choix {
            Some(Mode::Local) => {
                if let Some(a) = &self.situation.adresse {
                    ui.label(petit("Pour se connecter depuis le même réseau :".into(), TEXTE));
                    self.commande(ui, a);
                }
            }
            Some(Mode::Distant) => {
                if self.situation.cles == 0 {
                    ui.label(petit("Aucune clé n'est enregistrée sur ce compte : personne ne pourra entrer.".into(), ROUGE));
                } else {
                    ui.label(petit(format!("Clés acceptées sur ce compte : {}", self.situation.cles), TEXTE));
                }
                ui.label(petit(
                    "La box doit aussi laisser passer le port 22 vers cet ordinateur. L'adresse à donner est l'« IP Externe » du logiciel Mes Adresses IP.".into(),
                    GRIS,
                ));
            }
            Some(Mode::Desactive) => {
                ui.label(petit("Les connexions en cours sont coupées. Le réglage reste au redémarrage.".into(), GRIS));
            }
            None => {
                ui.label(petit("SSH est ouvert avec le réglage d'origine d'Ubuntu : réseau local et Internet, mot de passe accepté. Choisissez une des lignes.".into(), GRIS));
            }
        }
    }

    fn commande(&self, ui: &mut Ui, adresse: &str) {
        let t = format!("ssh {}@{adresse}", self.utilisateur);
        ui.horizontal(|ui| {
            Frame::new().fill(Color32::WHITE).stroke(Stroke::new(1.0, BORD)).inner_margin(Margin::symmetric(8, 5)).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(&t).monospace()).selectable(true));
            });
            if bouton(ui, "Copier", false).clicked() {
                ui.ctx().copy_text(t.clone());
            }
        });
    }
}

impl eframe::App for Appli {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        theme::capture_essai(&ctx);
        self.recevoir();

        egui::Panel::top("bandeau").frame(Frame::new()).show(ui, |ui| self.bandeau(ui));
        egui::Panel::bottom("boutons")
            .frame(Frame::new().fill(FOND2).inner_margin(Margin::symmetric(14, 8)).stroke(Stroke::new(1.0, BORD)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let change = self.travail.is_none() && self.choix.is_some() && self.choix != self.situation.choix();
                        ui.add_enabled_ui(change, |ui| {
                            if bouton(ui, "Appliquer", change).clicked() {
                                let m = self.choix.unwrap();
                                let (tx, rx) = channel();
                                let c = ctx.clone();
                                std::thread::spawn(move || {
                                    let _ = tx.send(appliquer(m));
                                    c.request_repaint();
                                });
                                self.travail = Some((m, rx));
                                self.message = None;
                            }
                        });
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            if self.travail.is_some() {
                                ui.label("En cours…");
                            } else if let Some((t, c)) = &self.message {
                                if *c == ROUGE {
                                    ui.label(RichText::new("Échec, voir ci-dessus").color(*c));
                                } else {
                                    ui.label(RichText::new(t).color(*c));
                                }
                            }
                        });
                    });
                });
            });
        egui::CentralPanel::default().frame(Frame::new().fill(FOND).inner_margin(Margin::same(14))).show(ui, |ui| {
            ui.label(RichText::new("Qui peut se connecter à cet ordinateur ?").font(police_gras(13.0)));
            ui.add_space(4.0);
            for m in Mode::TOUS {
                self.ligne(ui, m);
                ui.add_space(2.0);
            }
            ui.add_space(6.0);
            match &self.message {
                Some((t, c)) if *c == ROUGE => {
                    ui.add(egui::Label::new(RichText::new(t).font(police(12.0)).color(ROUGE)).selectable(true).wrap());
                }
                _ => self.conseils(ui),
            }
        });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(NOM)
            .with_inner_size([500.0, 420.0])
            .with_resizable(false)
            .with_app_id(APP),
        ..Default::default()
    };
    eframe::run_native(NOM, options, Box::new(|cc| Ok(Box::new(Appli::nouveau(cc)))))
}
