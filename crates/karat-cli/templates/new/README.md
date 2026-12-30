# {{name}}

A [Karat]({{karat_git}}) server with your own apps. Karat is a Frappe {{frappe_tag}} compatible server written in Rust;
the apps in `apps/` are Rust crates that are compiled into the server binary `target/release/karat`.

## Requirements

- [rustup](https://rustup.rs), a C compiler, and Git. The first build takes a while and needs several GB of disk space.
- MariaDB (tested with 11.8) and Redis (tested with 7.2). Set their addresses in `sites/common_site_config.json`.
  Git tracks that file, so that a clone of this project has it: never put a password or another secret in it.
  `new-site --set-default` and `set-config -g` write to the same file. `new-site` asks for the passwords it needs. If Redis
  needs a password, leave the address as it is and set `FRAPPE_REDIS_CACHE` and `FRAPPE_REDIS_QUEUE` in the environment,
  for example to `redis://:password@redis.example.com:6379`.
- The MariaDB client tools (`mariadb`, `mariadb-dump`) for `backup`, `restore`, `drop-site`, `uninstall-app`,
  `migrate --all-sites`, and `db-console`.

## Build

The Desk (the user interface in the browser) is the unmodified Frappe {{frappe_tag}} frontend. Karat does not ship it. You
build it once from the source of Frappe:

```sh
git clone {{karat_git}} ../karat
git -C ../karat checkout {{karat_ref}}
../karat/scripts/build-desk-bundle.sh --docker ~/desk-bundle   # needs Docker, rsync, and bc
```

No Docker? Leave out `--docker` and install Node.js 24 or later and Yarn 1. If you have a bench with Frappe {{frappe_tag}} on
which `bench build` has run, `../karat/scripts/vendor-upstream.sh --desk-bundle /path/to/frappe-bench/sites/assets
~/desk-bundle` copies the files from there.

```sh
export KARAT_DESK_BUNDLE=~/desk-bundle
cargo build --release
```

The binary then contains the Desk. Read `THIRD_PARTY_NOTICES.md` in the Karat checkout before you give it to others.

To build without the Desk, for example for a server that only answers API calls, use
`cargo build --release --no-default-features`. Such a binary can still serve the Desk from a directory:
`--assets /path/to/frappe-bench/sites/assets`.

## Run

Run these commands in this directory. Karat keeps its sites in `sites/`.

```sh
target/release/karat new-site my-site.localhost --set-default
target/release/karat --site my-site.localhost set-config host_name http://my-site.localhost:8021
target/release/karat dev
```

`new-site` asks for the MariaDB super user (press Enter for `root`), its password, and a new Administrator password. `dev`
runs the web server, the background worker, and the scheduler. Open <http://my-site.localhost:8021> and log in as
`Administrator`. The setup wizard opens at the first login.

`host_name` is the address in links that Karat sends by email. Without it, some links have no port and do not open. Behind a
proxy, use the public address, such as `https://erp.example.com`.

## Add an app

```sh
target/release/karat new-app my_app
cargo build --release
target/release/karat --site my-site.localhost install-app my_app
```

`new-app` writes `apps/my_app` and adds the app to `Cargo.toml` and `src/main.rs`. Restart `karat dev` after every build.

- `apps/my_app/src/` holds the code. Functions with `#[karat::whitelist]` are API methods once they are listed in
  `src/lib.rs`.
- `apps/my_app/my_app/` holds the DocTypes and other files, in the same layout as a Frappe app. After a change to a DocType
  file, build and run `target/release/karat --site my-site.localhost migrate`. Until then the new binary only lets users
  read the site. List a new DocType in `src/lib.rs`.

`target/release/karat --help` lists all commands.
