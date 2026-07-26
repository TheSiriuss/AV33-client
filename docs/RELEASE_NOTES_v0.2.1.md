# AV33 Client v0.2.1

## TUI fix

- The invite-key field no longer replaces the end of a complete or partially
  entered key with an ellipsis.
- The full normalized AV33 key remains visible after the field loses focus.
- Regression coverage checks every intermediate key length in a compact
  terminal.

Update the Linux TUI:

```sh
curl -Ls https://github.com/TheSiriuss/AV33-client/raw/main/i|sh
```
