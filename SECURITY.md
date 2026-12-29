# Security policy

## Reporting a vulnerability

Report privately through GitHub: this repository's Security tab, "Report a vulnerability". Please do not open a public issue for something that can be abused. Say which system you use (macOS, Windows, Linux), the Vesper version, and what happened.

One person maintains this. I aim to reply within about 7 days and make no promise about when a fix is out.

## Supported versions

Only the latest release and the latest commit on `main`.

## In scope

Vesper can click and type on your computer, so these matter most:

- a step that the README says needs your yes, but runs without it
- text on a web page, in a file or in a window that makes Vesper do something you did not ask for
- another user of the computer, or a program from the network, reaching the socket or pipe for AI agents
- typing into a password field, or a key or password ending up in the log
- an update that does not come from this repository

## Out of scope

The gaps the README lists itself, and a computer on which someone already runs programs as your user.

## Check a download

Files released after 0.4.26 carry a signed record of where they were built:

    gh attestation verify Vesper-Setup.exe -R abdelrahmanwesamgad/vesper

Nobody outside this project has audited Vesper.
