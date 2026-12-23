#!/bin/bash
# bash tests/install.sh <packages…>: installs them on GitHub's machines. When Ubuntu's nearest server crawls, the download
# goes on from another one.
sudo apt-get update -q
for _ in 1 2 3; do
  sudo timeout 150 apt-get install -qyd --no-install-recommends "$@" && break
  sudo sed -i /azure/d /etc/apt/apt-mirrors.txt
done
sudo apt-get install -qy --no-install-recommends "$@"
