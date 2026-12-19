# Accès SSH

Petite fenêtre pour Ubuntu qui ouvre ou ferme l'accès SSH à l'ordinateur :

- **Désactivé** : SSH est arrêté et les connexions en cours sont coupées ;
- **Réseau local seulement** : les appareils du même réseau (et d'un VPN relié) ;
- **Accès distant** : aussi depuis Internet, avec une clé seulement, mot de passe refusé.
  La box doit en plus laisser passer le port 22 vers l'ordinateur.

Fermer ne demande pas de mot de passe, ouvrir le demande. Le choix reste après un
redémarrage. Rien n'est changé tant qu'on n'a pas appuyé sur Appliquer.

Si on désinstalle le logiciel, la limite « réseau local » et la clé obligatoire
sont enlevées ; SSH reste démarré ou arrêté, comme il était.

À savoir :

- si on ferme SSH en étant soi-même connecté par SSH, on est coupé, et il faut
  être devant l'ordinateur pour le rouvrir ;
- l'accès distant n'a pas encore été essayé depuis Internet à travers une box.

## Installer

Il faut Ubuntu 26.04 ou plus récent, sur un PC 64 bits (amd64).

Télécharger le `.deb` de la [dernière version](https://github.com/jbandrivet/acces-ssh/releases/latest), puis :

    sudo apt install ./acces-ssh_*_amd64.deb

Le programme apparaît ensuite dans le menu sous le nom « Accès SSH ».

## Fabriquer le paquet

    packaging/make-deb.sh

Licence GPL 3 ou ultérieure.
