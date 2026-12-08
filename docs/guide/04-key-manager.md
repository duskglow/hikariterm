# The key manager

**Settings › SSH keys** holds the SSH keys HikariTerm can use. A saved SSH session picks one in its **SSH key** field.

## Generate a key

1. Click **Generate key…**.
2. Enter a **Name** and choose a **Type**: **Ed25519 (recommended)**, **ECDSA P-256**, **RSA 3072** or **RSA 4096** (for older servers; slow to generate).
3. Optionally change the **Comment** (shown next to the key on servers) and set a **Passphrase**. With a passphrase you can tick **Save the passphrase in Windows Credential Manager** (the Secret Service keyring on Linux).
4. Click **Generate**.

The key is stored in OpenSSH format in the `keys` folder inside the settings folder (badge **Stored by HikariTerm**).

## Use an existing key

1. Click **Import or link key…**.
2. Pick the **Private key file** (OpenSSH, PEM or PuTTY `.ppk`; the private key, not the `.pub` file). **Browse…** starts in `~/.ssh`.
3. Choose:
   - **Use the file where it is** (**Link**): HikariTerm reads the file in place and picks up changes to it. Badge **Linked file**.
   - **Copy it into HikariTerm** (**Import**): copies it into the `keys` folder. PuTTY and PEM keys are converted to OpenSSH format.
4. If the key has a passphrase, HikariTerm asks for it.

## Put your public key on a server

- **Install on server…** picks a saved SSH session, connects to it (asking for a password if needed) and adds the public key to `~/.ssh/authorized_keys` there, like `ssh-copy-id`. A key that is already there isn't added twice.
- **Copy public key** copies the one-line public key, for pasting into a server's `authorized_keys` or a web service such as GitHub.

Then set the key in the session's **SSH key** field (right-click the session › **Edit…**).

## Other actions

- Click a key's name to rename it.
- **Forget saved passphrase** removes a saved passphrase; you'll be asked next time.
- **Delete** removes the key from HikariTerm. A key stored by HikariTerm is deleted from the `keys` folder (this can't be undone); a linked file is left where it is. Sessions that used the key fall back to the agent and passwords.

HikariTerm never changes, moves or deletes anything in your `~/.ssh` folder.
