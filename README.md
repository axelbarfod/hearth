# hearth

Starts World of Warcraft directly through `umu-launcher`, without opening the
Battle.net client, on a Proton version you choose. It uses the prefix that
Omarchy's Battle.net installer creates (`~/Games/battlenet`).

    hearth list               installed WoW versions
    hearth play retail        start one; also: hearth play forever
    hearth client             start the Battle.net client
    hearth proton             installed Proton versions and the one in use
    hearth proton pin 11-20   always use this version
    hearth proton unpin       back to the newest installed version

`play` and `client` accept `--dry-run`. Ctrl+C closes the game.

## Good to know

- The game asks for your login, because the client normally supplies it.
- Patches still come from the Battle.net client.
- hearth never downloads Proton. The pin applies only to what hearth starts:
  Omarchy's own Battle.net shortcut always uses the latest GE-Proton. Use
  `hearth client` to keep the client on the pinned version.
- One prefix can only run one Proton version at a time. If Battle.net is open on
  a different version from the pin, hearth stops and says so. `--use-running`
  overrides that once.
- If hearth started the session, it keeps waiting after your game closes until
  everything in it has closed, since stopping would close Battle.net or other
  games too. Press Ctrl+C twice to leave it running and get your terminal back.
- `hearth client` does not match the display scaling to your monitor, which
  Omarchy's shortcut does on each launch.

## Tested so far

With GE-Proton11-20, up to the login screen:

- `play` for Retail and Forever, with Battle.net closed and with it open
- `client`, including quitting it while a game it shares a session with keeps running
- nothing left running in the prefix after each cold start

After the last program closes, the session takes about 20 seconds to shut down.
Not yet tested: logging in and playing, and running on a different Proton version.

## Files

- `~/.config/hearth/config.toml`: `proton`, `prefix`, `proton_dir`, `umu_run` (all optional)
- `~/.local/state/hearth/<name>.log`: umu and Proton output of the last launch

## Build

    cargo test
    cargo build --release
    install -Dm755 target/release/hearth ~/.local/bin/hearth
