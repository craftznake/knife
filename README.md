# Knife

A Rust-based CLI tool which includes my daily development tools/toils.

### How to use

1. **Install cargo (we need cargo to build the knife)**

   ```bash
   nix develop

   # or:
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```
2. **Install knife to your bin path**:
    ```bash
    make install
    ```
    this will install knife to `~/.cargo/bin`, make sure your PATH include this one, if not:
    ```bash
    export PATH=$PATH:~/.cargo/bin
    ```
3. Register knife completion in your active shell:
   ```bash
   # bash
   eval "$(COMPLETE=bash knife)"
   ```
   ```zsh
   # Requires compinit (typically enabled in .zshrc).
   eval "$(COMPLETE=zsh knife)"
   ```
   ```fish
   COMPLETE=fish knife | source
   ```
   `knife completion <shell>` remains available for static completions, but does not suggest resource identifiers or kube contexts. Dynamic completions use the local recents cache for resource identifiers and the active kubeconfig for context names; set `KNIFE_DISABLE_RECENTS=1` to opt out of recents.
3. Enjoy knife :)
    ```bash
    knife echo --debug # this will start echo server
    ```

## AWS / Kubernetes aliases

Knife is alias-centric. An **alias** is one environment (for example `grab-stg`)
and owns one split AWS config plus one split kubeconfig:

```text
~/.aws/conf.d/<alias>.conf    # sso-session + profiles for this alias
~/.kube/conf.d/<alias>.yaml   # clusters/contexts for this alias
```

The directories are the registry: adding `<alias>.conf` or `<alias>.yaml`
registers the alias. Profiles and clusters stay grouped under the alias that
represents their account/tier.

```bash
knife alias ls                       # aliases and their config file paths
knife alias ls --json
knife profile ls                     # PROFILE  ROLE  ALIAS  ACCOUNT
knife profile ls --alias grab-stg
knife profile add                    # pick an alias (or create one), then `aws configure sso`
knife profile add --alias grab-stg   # add a profile to an existing alias
knife profile add --alias grab-stg --profile grab-stg-mesh
```

`knife profile add` is just `aws configure sso` with `AWS_CONFIG_FILE` pointed
at `~/.aws/conf.d/<alias>.conf`, so credentials/SSO sessions stay in the normal
AWS cache while profiles are written into the alias file. `knife profile ls`
reads those files only: it shows each profile's role and account without
calling AWS.

### Pinned sessions

`knife login` authenticates an SSO profile and pins the whole alias context
to the current pane by spawning a shell (aws-vault style):

```bash
knife login                    # pick from every profile, alias comes along
knife login grab-stg-mesh      # profile; its alias is inferred
knife login grab-stg           # profile `grab-stg`, else alias fallback
knife login grab               # unambiguous prefix is enough
knife login --alias grab-stg   # scope the picker to one alias
# pin a non-default kube context
knife login grab-stg-mesh --context <kube-context>
```

Profile names complete from `~/.aws/conf.d/*.conf` (offline), so
`knife login grab-stg<Tab>` works without touching AWS.

What it does:

1. Resolves the profile: an exact profile name beats an alias of the same
   name, an unambiguous prefix is accepted, and anything else opens one
   picker over every profile (labelled with its alias and account). `--alias`
   scopes that picker, and `--profile` is equivalent to the positional. The
   alias is taken from the profile's config file, so it never has to be typed
   twice.
2. Checks `~/.aws/sso/cache` for an unexpired access token for that profile.
   If one exists, the browser round trip is skipped; otherwise it runs
   `aws sso login --profile <name>` with `AWS_CONFIG_FILE` set to the alias file.
3. Records the session in `~/.knife/sessions/<id>.json`.
4. `exec`s `$SHELL` with the alias pinned (or, with `--hc`, starts a persistent
   hc terminal and attaches to it):

   | Variable | Value |
   | --- | --- |
   | `AWS_CONFIG_FILE` | `~/.aws/conf.d/<alias>.conf` |
   | `AWS_PROFILE` | selected profile |
   | `AWS_REGION` / `AWS_DEFAULT_REGION` | profile/alias region |
   | `KUBECONFIG` | `~/.knife/sessions/<id>.kubeconfig` (copy of the alias file) |
   | `KNIFE_ALIAS` | alias name |
   | `KNIFE_SESSION_ID` | session id |

   Inherited static credentials (`AWS_ACCESS_KEY_ID`, `AWS_SESSION_TOKEN`, …)
   are removed so the alias profile always wins. If the alias has no
   kubeconfig, `KUBECONFIG` is cleared instead of leaking another alias'
   clusters.

Exit the shell to leave a plain session. With `--hc`, Ctrl+\ detaches and the
session keeps running; exit the shell to end it. Everything inside it — `knife aws …`,
`aws`, `kubectl`, `terraform`, SDKs — sees the same alias, profile, region and
kubeconfig. Starship's `[aws]` module shows the profile because it reads
`AWS_PROFILE`.

Every session gets its own kubeconfig copy at
`~/.knife/sessions/<id>.kubeconfig`, pre-pointed at `--context` (or the alias
file's own `current-context`). `knife kube use` and `knife kube ns` edit that
copy, so two panes can sit on different clusters of the same alias, and
`~/.kube/conf.d` is a read-only registry for knife.

Non-interactive use stays scriptable: when stdin is not a TTY (or with
`--no-shell`) knife prints the resolved alias/profile/region/paths as JSON
instead of execing a shell.

```bash
knife login --alias grab-stg --no-shell
knife login --profile grab-stg-mesh --no-shell
knife login --alias grab-stg --shell zsh
knife session ls                            # live pinned sessions
knife session ls --json                     # machine-readable
```

#### Persistent sessions with `hc`

`--hc` runs the pinned shell in a herdr-core terminal instead of `exec`ing it
in the current pane. `hc` (herdr-core) is optional; knife only calls it when
you ask for an hc-backed session.

```bash
knife login grab-stg --profile grab-stg-mesh --hc
# Ctrl+\ detaches; the shell keeps running.

knife session switch              # fuzzy picker over live hc sessions
knife session switch 86436        # by session id
knife session switch grab-stg     # by alias/profile (picker if ambiguous)
knife session switch t3           # by hc address
```

`hc` labels each terminal with `knife.managed=1` plus the session id, alias,
profile, region, context and paths. `knife session ls` discovers those
terminals even if the local session record was lost, and shows their hc
address in the `HC` column.

Plain sessions (without `--hc`) are still bound to the pane that started them:
an already-running shell cannot be re-parented into another terminal. Use
tmux/herdr panes to switch those; `knife session switch` only attaches to
hc-backed sessions.

### Listing EKS clusters

```bash
knife aws eks clusters                   # one name per line
knife aws eks clusters -o json           # JSON array of cluster names
```

The command uses the active profile and region (`--profile` / `--region` also
work), so inside a pinned session it targets that alias' account.

### Switching kube context inside a session

The pinned shell has `KUBECONFIG` set, so knife can operate on the same file:

```bash
knife kube current                    # context + effective namespace
knife kube current --json
knife kube ls                         # short names for the current AWS account
knife kube ls -o wide                 # full context names (EKS ARNs)
knife kube ls --all                   # include contexts from other accounts
knife kube use                        # fuzzy picker (current account)
knife kube use <context>              # short name or full context
knife kube <context>                  # shortcut for `kube use`
knife kube ns <namespace>             # set namespace on the current context
knife kube use --kubeconfig <path> <context>  # explicit file
```

`knife kube` with no arguments lists contexts. With dynamic completions
registered, `knife kube <Tab>` suggests subcommands and context names, and
`knife kube use <Tab>` suggests context names. `knife kube use` without a
context opens a fuzzy picker (on a TTY).

Kubeconfig files can contain contexts from more than one AWS account, so
`kube ls`, completion, and the picker show only contexts whose EKS ARN account
matches the active profile's `sso_account_id` (or `role_arn` account). Local
contexts without an ARN account are kept. Use `knife kube ls --all` to see
every context in the file.

`knife kube use` edits the active kubeconfig, which inside a session is always
the private `~/.knife/sessions/<id>.kubeconfig`; the alias file stays untouched.
Starship reads the same file on every prompt, so the
cluster/context/namespace segment updates immediately.

There is no shared "last alias/profile" state file: the context lives in the
environment of the pane that logged in. Pass `--alias`/`--profile` for one-off
commands that need a different identity.

Override the discovery directories with `KNIFE_AWS_ALIAS_DIR`,
`KNIFE_KUBE_ALIAS_DIR`, `KNIFE_AWS_DIR` or `KNIFE_KUBE_DIR`.

## Development Setup

This project uses Nix for reproducible development environments.

### Prerequisites

- [Nix](https://nixos.org/download.html) installed on your system
- [direnv](https://direnv.net/) (optional, but recommended)


### Development

1. **Clone the repository and enter the development shell:**

   ```bash
   # With direnv (recommended)
   direnv allow

   # Or manually
   nix develop
   ```

2. **Build the project:**

   ```bash
   cargo build
   ```

3. **Run the project:**

   ```bash
   cargo run
   ```


### Available Commands

- `make build` - Build the project
- `make run` - Run the project
- `make test` - Run tests
- `make clean` - Clean build artifacts
- `make fmt` - Format code with rustfmt
- `make check` - Run cargo check
- `make dev` - Enter development shell
- `make install` - Install the binary

### Development Tools

The Nix development environment includes:

- **Rust toolchain** (stable with rust-src, rustfmt, clippy)
- **Development tools**: cargo-edit, cargo-watch, cargo-audit, cargo-outdated
- **Language server**: rust-analyzer
- **Build tools**: pkg-config, openssl
- **Git tools**: git, gh (GitHub CLI)
- **Utilities**: jq, curl, wget

### Building with Nix

You can also build the project using Nix directly:

```bash
nix build
```

This will create a `result` symlink with the built binary.

### Configuration Files

- `flake.nix` - Main Nix flake configuration
- `.envrc` - direnv configuration
- `shell.nix` - Backward compatibility shell
