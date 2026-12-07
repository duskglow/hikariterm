# Website

The home page at https://hikariterm.com: plain HTML and CSS, no build step. The server's
document root is this folder; publishing is a `git pull` on the server.

Point the document root at `website/`, not at the repository root, so `.git` and the rest of
the repository aren't served.

`favicon.svg` is a copy of `src-tauri/icons/app-icon.svg`. Images such as logos and the
mascot go in `images/`: `tomo.jpg` is Tomo, the mascot, and `tomo-icon.jpg` is her head,
used as the header logo, the share image and the touch icon.

## Downloads and updates

Installers stay on GitHub Releases; the page links to the latest release.

Installed copies of HikariTerm look for updates at
`https://hikariterm.com/updates/latest.json` (the `UPDATER_ENDPOINT` repository variable,
built into each release). The server redirects that address to the `latest.json` attached
to the latest GitHub release, so nothing has to be uploaded here when a release is
published, and the address can be moved elsewhere later without breaking installed copies.

nginx:

```nginx
location = /updates/latest.json {
    return 302 https://github.com/duskglow/hikariterm/releases/latest/download/latest.json;
}
```

Apache (in the site config, or `.htaccess` with `mod_alias`):

```apache
Redirect 302 /updates/latest.json https://github.com/duskglow/hikariterm/releases/latest/download/latest.json
```

Keep it a temporary (302) redirect: the target changes meaning with every release, and a
cached permanent redirect could pin clients to an old answer.

Check it with:

```bash
curl -sIL https://hikariterm.com/updates/latest.json | grep -iE '^(HTTP|location)'
```

Until the first release is published, GitHub answers the final hop with 404; after that it
should end in 200.
