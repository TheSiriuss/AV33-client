# AV33 public client boundary

The public repository is a client repository, not an infrastructure mirror.

## Public

- Native Rust/Iced GUI source, Linux TUI, plain user CLI, and their tests.
- Local VPN runner, client configuration builders, and process lifecycle code.
- Protocol profile models needed to consume a redeemed invite.
- Embedded core resolver and reproducible client build scripts.
- Single-file portable state footer.
- Checksum-verifying `curl | sh` installer.
- User-facing documentation and API request/response shapes used by the client.
- Atlas-map vectors, nautical SVG artwork, and release screenshots.

## Private

- Invite creation, redemption storage, revocation, and owner administration.
- Device-concurrency enforcement and per-key aggregate rate limiting.
- Agent implementation and its persistent database.
- Server provisioning, distro update plans, SSH automation, and secret rotation.
- Deployment inventory, operator credentials, payment processing, and Telegram bot backend.
- Production monitoring, abuse controls, and internal operational tooling.

The public client may call `/join`, `/access`, and `/health`. Publishing those
contracts does not require publishing their server implementation.

The production Windows executable embeds a private local orchestrator and
protocol runtimes. The public Rust GUI source can be compiled in source-only
mode, but reproducing the production single-file package requires the private
release pipeline.

## Export rule

The public source export must be dependency-closed for `cmd/av33-tui` and
`cmd/av33-cli-client`, and must fail if either imports any of these private
packages:

- `internal/agent`
- `internal/appserver`
- `internal/install`
- `internal/invites`
- `internal/protocoltest`
- `internal/serverconfig`
- `internal/sshinstall`
- `internal/sshtunnel`
- `internal/store`

The private AV33 repository remains the release source of truth. Public client
releases are produced from an allowlisted export, tested in isolation, and
published only after secret scanning and artifact checksum verification.
