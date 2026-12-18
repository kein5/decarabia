# Decarabia 0.1.0 (draft)

Decarabia manages local AI model packages on Linux and Windows. This first release takes a project from a trusted local catalog to a verified installation. Bring the catalog, terms and model files with you. The CLI makes no downloads and runs no inference.

The command is `decarabia` (`decarabia.exe` on Windows). Run `decarabia --version` to check for `decarabia 0.1.0`.

Follow the [offline demo](../README.md#offline-demo) in the source tree. Review both terms before approving the lock digest. Keep the original project, catalog, terms, lock and source files together to reproduce the installation on a machine with the same target.

Use a private local store on a single filesystem. Each import needs space for missing blobs, a full copy of every selected file and a 64 MiB margin. The check cannot prevent other programs from consuming space. Keep previous generations until you have verified the new one. An interruption may leave unregistered files. There is no automatic repair or cleanup.

The MIT license covers Decarabia. For third-party terms, see `THIRD-PARTY-NOTICES.txt` and `COPYRIGHT-library.html` alongside the executable. Check the terms for each model separately.
