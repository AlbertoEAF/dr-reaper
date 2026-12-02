# Dr. Reaper

A set of rust utilities to sanitize, cleanup and heal Reaper DAW projects.

The main use for now is to interactively look for missing media items on your disk and propose which files to copy onto the project folder.

Examples:

![Scanning projects for missing media](docs/img/2026-12-01%20-%20dr-reaper%20-%20fix%20project%20media%20missing%20-%204%20-%20success.png)

![Selecting files with groups](docs/img/2026-12-01%20-%20dr-reaper%20-%20fix%20project%20media%20missing%20-%206%20-%20missing%20files%20forever.png)

## How it works?

This works by first creating an index file `index.fsentries` of all files, folders and links in your filesystem which can be efficiently queried. This index can span multiple machines reachable through the network as well.

