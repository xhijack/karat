<img src="crates/karat-http/brand/karat-logo.svg" alt="" width="72">

# Karat Framework

Karat is a reimplementation of the [Frappe Framework](https://github.com/frappe/frappe) v16 server in Rust.
The goal is to stay compatible with three things:

- the database schema of existing Frappe sites;
- the HTTP API;
- the unmodified Frappe Desk, the user interface in the browser.

Karat is one binary: web server, realtime server, background worker, scheduler, and a command line that follows `bench`.
It needs MariaDB and Redis, but no Python and no Node.js. It does not run Python apps, so ERPNext does not work on it.

Karat is not affiliated with, endorsed by, or supported by Frappe Technologies. "Frappe" and "ERPNext" are names
of their respective owners.

## Status

To install it, go to [Install and run](#install-and-run).

Karat is early-stage and not production-ready. There is no release yet: you build it from source. Development follows the
milestones in [SPEC.md](SPEC.md):

| Milestone | Scope | Status |
| --- | --- | --- |
| M0 | Foundation and test tools | done |
| M1 | Thin slice up to Desk | done |
| M2 | Complete reads | done |
| M3 | Complete writes | done |
| M4 | Desk for regular users | done ([report](docs/m4/report.md)) |
| M5 | Customization and collaboration | done ([report](docs/m5/report.md)) |
| M6 | Standalone: create, run, and upgrade sites without Frappe | done ([report](docs/m6/laporan.md)) |
| M7 | Hardening | in progress ([decisions](docs/m7/decisions.md)) |

On a site made with Karat you can go through the setup wizard, manage users and roles, create DocTypes and customize forms,
work with documents, comments, and attachments, run workflows and reports, print to HTML, send email through SMTP, and use
the REST API. [What does not work yet](#what-does-not-work-yet) is a longer list; read it before you try Karat.

Compatibility is checked by differential testing: every scenario under `scenarios/` runs against a real Frappe v16.63.1
and against Karat, and the responses and database changes are compared. Known, intentional differences are listed in
[docs/deviations.md](docs/deviations.md).

Project documentation, including the specification, decisions, and research notes, is written in Indonesian. The code and the
command line are in English.

## Install and run

### Requirements

- Linux on x86-64, Git, and a C compiler
- [rustup](https://rustup.rs); it installs the pinned toolchain from `rust-toolchain.toml` on first use
- MariaDB (tested with 10.11 and 11.8), with a super user who can log in with a password; see
  [below](#mariadb-on-debian-and-ubuntu) for Debian and Ubuntu
- Redis (tested with 7.0, 7.2, and 8.0)
- MariaDB client tools (`mariadb`, `mariadb-dump`) for `backup`, `restore`, `drop-site`, `uninstall-app`,
  `migrate --all-sites`, and `db-console`; `gpg` for encrypted backups
- About 5 GB of free disk space for the build, including the Rust toolchain

On Debian 13 and Ubuntu 24.04 these packages are enough, next to rustup:

```sh
sudo apt install git gcc curl rsync bc gnupg mariadb-server mariadb-client redis-server
```

#### MariaDB on Debian and Ubuntu

There `root` can log in to MariaDB only through the local socket, as the system user `root`. Karat connects over TCP with a
password, so give it a super user of its own:

```sh
sudo mariadb <<'SQL'
CREATE USER 'karat_admin'@'localhost' IDENTIFIED BY 'choose-a-password';
GRANT ALL PRIVILEGES ON *.* TO 'karat_admin'@'localhost' WITH GRANT OPTION;
SQL
```

Karat asks for this user when you create, restore, or drop a site. It does not store the password.

### 1. Get the Desk files

The Desk files are not in this repository. You build them once from the source of Frappe v16.63.1 and compile them into the
binary. You do not have to install Frappe for that.

```sh
git clone https://github.com/xhijack/karat.git
cd karat
```

**With Docker** (your user must be allowed to run `docker`):

```sh
scripts/build-desk-bundle.sh --docker ~/desk-bundle
```

**Without Docker** you need Node.js 24 or later and Yarn 1 (`npm install -g yarn`):

```sh
scripts/build-desk-bundle.sh ~/desk-bundle
```

Either way the script downloads Frappe and its npm packages and builds them in `target/desk-build`, which takes a few minutes
and about 5 GB. You can delete that directory afterwards.

**If you have a bench** with Frappe v16.63.1 on which `bench build` has run, you can copy the files from there instead:

```sh
scripts/vendor-upstream.sh --desk-bundle /path/to/frappe-bench/sites/assets ~/desk-bundle
```

This copies the files of every app in that directory, not only those of Frappe.

### 2. Build Karat

```sh
KARAT_DESK_BUNDLE=~/desk-bundle cargo build --release -p karat-cli --features desk-bundle
```

It took 11 minutes with three jobs (`-j 3`) on an empty Debian machine. If the build runs out of memory, add `-j 2`.

The binary is `target/release/karat`. It is about 166 MB and contains everything it needs. Read
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) before you give it to others.

You can also build without the Desk, for a server that only answers API calls: `cargo build --release -p karat-cli`. Such a
binary can still serve the Desk from a directory: `--assets /path/to/frappe-bench/sites/assets`.

### 3. Prepare a directory for your sites

Karat keeps its sites in `var/sites` below the directory in which you run it. Use a directory outside the repository:

```sh
mkdir -p ~/karat-server/var/sites
cp target/release/karat ~/karat-server/
cd ~/karat-server
```

Create `var/sites/common_site_config.json` with the addresses of your MariaDB and Redis:

```json
{
 "db_host": "127.0.0.1",
 "db_port": 3306,
 "redis_cache": "redis://127.0.0.1:6379",
 "redis_queue": "redis://127.0.0.1:6379"
}
```

Always write the Redis addresses. Without them Karat uses the ports of a bench, 13311 and 11311.

### 4. Create a site and start Karat

```sh
./karat new-site my-site.localhost
./karat dev
```

`new-site` asks for the MariaDB super user (such as `karat_admin`; Enter means `root`) and its password and, after about a
minute, for a new Administrator password. `dev` runs the web server, the worker, and the scheduler in one process. Press
Ctrl+C to stop it.

Open <http://my-site.localhost:8021> and log in as `Administrator`. Karat picks the site from the host name in the address,
like Frappe, so `127.0.0.1` does not work. The setup wizard asks for language, country, time zone, and currency, and for the
first user. After that you land in the Desk. You can choose any language, but the texts of the Desk stay in English for now.

### Run the parts separately

`dev` is meant for trying things out. The same parts can run as three processes:

```sh
./karat serve      # web server and realtime
./karat worker     # background jobs
./karat schedule   # scheduled jobs
```

`serve` sees a new site at once. `worker`, `schedule`, and `dev` read the list of sites when they start, so restart them after
`new-site`.

Karat listens only on the local machine, on port 8021, by default (`--bind` changes that) and does not speak HTTPS. To reach it from other
machines, put a reverse proxy in front of it that passes on the `Host` header and WebSocket connections. There are no
ready-made systemd or nginx files yet.

Links in emails use the address in `host_name`. Set it to the address that your users open, including the port:

```sh
./karat --site my-site.localhost set-config host_name http://my-site.localhost:8021
```

To send email, create an Email Account for your SMTP server in the Desk.

### Everyday commands

The commands follow `bench`. `karat` below is `./karat`; run it in the directory that contains `var/`.

| Command | Purpose |
| --- | --- |
| `karat --site my-site.localhost backup --with-files` | Back up the database, config, and files to `private/backups` of the site |
| `karat --site my-site.localhost --force restore <file.sql.gz>` | Replace the site database with a backup |
| `karat --site my-site.localhost migrate` | Run pending patches and sync the site schema with the apps |
| `karat migrate --all-sites` | After an upgrade: close, back up, migrate, and reopen every site |
| `karat doctor` | List what your sites use that Karat does not support |
| `karat --site my-site.localhost list-apps` | List the installed apps |
| `karat --site my-site.localhost enable-scheduler` | Turn on scheduled jobs (the setup wizard does this on a new site) |
| `karat --site my-site.localhost set-admin-password` | Change the Administrator password |
| `karat --site my-site.localhost clear-cache` | Clear the site cache |
| `karat --site my-site.localhost execute frappe.client.get_count --kwargs "{'doctype': 'User'}"` | Call an API method or an app function |
| `karat --site my-site.localhost db-console` | Open the MariaDB client on the site database |
| `karat drop-site my-site.localhost` | Back up and delete the site; its directory moves to `var/archived/sites/` |
| `karat --help` | All commands |

Like `bench`, `backup` first deletes the files in `private/backups` that are older than 23 hours (`keep_backups_for_hours` in
the site config changes that). Copy the backups that you want to keep to another place.

`doctor` only reads. It exits with 3 when a site uses something that does not work on Karat, with 1 when it could not read
something, and otherwise with 0. Lines marked `WARNING` or `INFO` do not change the exit code.

### Upgrade

1. Build the new binary.
2. Stop Karat, replace the binary, and start Karat again. Sites that are behind the new binary are now read-only.
3. Run `./karat migrate --all-sites`.

The command backs up every site before it changes it. A site that fails stays closed and does not stop the other sites; the
command prints how to restore it and exits with code 1.

### Try a site from Frappe

Always work on a copy, never on a production database. The site must have only the `frappe` app and must already be on
v16.63.1; upgrade it with `bench migrate` first if it is older.

1. Make a backup with `bench backup` and create a new site with `./karat new-site`.
2. Copy `encryption_key` from the old `site_config.json` into `var/sites/my-site.localhost/site_config.json`.
3. Restore the backup into the new site: `./karat --site my-site.localhost --force restore <file.sql.gz>`. This asks for the
   same MariaDB login as `new-site`.
4. Run `./karat --site my-site.localhost doctor` before you log in. It lists Server Scripts, custom apps, and other settings
   that do not work on Karat, and warns when one of them would block every login.

### Build your own app

Karat apps are Rust crates that are compiled into the server, so an app needs a binary of its own. `karat new` creates a
project for that in the current directory. Run this in the directory that contains your clone of this repository:

```sh
~/karat-server/karat new my-project --karat-rev "$(git -C karat rev-parse HEAD)"
cd my-project
~/karat-server/karat new-app my_app
KARAT_DESK_BUNDLE=~/desk-bundle cargo build --release
```

There is no Karat release yet, so `--karat-rev` is required, and the commit must be on GitHub.

The new binary, `target/release/karat` in the project, contains Karat, the Desk, and your app. Use it instead of the one you
built before, and run it in the project directory: it keeps its sites in `sites/` there. Check the MariaDB and Redis addresses
in `sites/common_site_config.json`, create a site with `new-site`, and install the app on it:

```sh
target/release/karat --site my-site.localhost install-app my_app
```

The `README.md` in the project explains the rest: where the code and the DocTypes of an app go, and what to do after a change.

### Configuration

| Option | Environment variable | Default |
| --- | --- | --- |
| `--sites` | `KARAT_SITES` | `var/sites` (`sites` in a project made with `karat new`) |
| `--apps` | `KARAT_APPS` | `var/apps` |
| `--assets` | `KARAT_ASSETS` | `var/assets` |
| `--bind` (`serve`) | `KARAT_BIND` | `127.0.0.1:8021`, `[::1]:8021` |
| `--db-max-connections` (`serve`, `dev`, `worker`, `schedule`) | `KARAT_DB_MAX_CONNECTIONS` | `16` per site in `serve` and `dev` |

MariaDB must allow more connections than the requests, jobs, and scheduled jobs that run at the same time. Karat closes a
connection that was idle for ten seconds. When MariaDB refuses a new one, Karat waits for a free connection for up to 30 seconds
and writes a warning to the log.

`--apps` and `--assets` are only needed to read app or Desk files from disk instead of from the binary; the directories do not
have to exist.

Database and Redis settings are read from `common_site_config.json` and `<site>/site_config.json` in the sites directory, with
the same keys as Frappe. If Redis needs a password, set `FRAPPE_REDIS_CACHE` and `FRAPPE_REDIS_QUEUE` in the environment, for
example to `redis://:password@redis.example.com:6379`.

Desk comes with two Karat themes, each in light and dark: **Graphite** (graphite with rust orange, the default) and **White Paper**
(white with blue). Every user picks one in Desk under *Switch Theme*. The site default, also used on the login page, is set with:

```sh
./karat --site my-site.localhost set-config karat_theme paper   # or graphite
```

Use `0` to get Frappe's original colors and font instead (the Karat logo stays). Changes take effect within a minute.

Your own styles load after the theme, so they win. List them in the site config:

```sh
./karat --site my-site.localhost set-config -p app_include_css "['/files/my.css']"
```

The design is described in [docs/design-system.md](docs/design-system.md) (in Indonesian).

## What does not work yet

A feature that is missing usually answers with a `NotImplementedError` (HTTP 501) instead of a wrong result, and the Desk shows
it as an error message. A few are skipped without a message, such as translations and some scheduled jobs. This is what you
will notice as a user:

**Apps and code**

- Python apps, including ERPNext and HRMS, do not run, and neither do Python hooks. This will not change: apps for Karat are
  written in Rust.
- Server Scripts never run. Karat answers like a Frappe site on which Server Scripts are turned off, also in the future.
- `developer_mode` does not write app files from the Desk. Edit the JSON files of your app instead.

**Documents and the Desk**

- About a hundred built-in DocTypes can be opened but not saved. Most of them belong to a feature in this list.
- Workspaces can be edited, but the sidebar and the dock cannot. The calendar view works for Event, not for ToDo.
- Documents cannot be renamed or merged. Users cannot be deleted; disable them instead.
- A document with a value in a Phone field cannot be saved.
- Data Import does not work.
- The texts of the Desk are in English, whatever language you choose. Only the Translation records of the site itself are used.

**Automation**

- Notification, Webhook, Assignment Rule, Auto Repeat, Milestone Tracker, and Automation Flow do not run. While one of them is
  active for a DocType, documents of that DocType cannot be saved. An active Notification on User blocks every login.
- Workflows run, but not with conditions on transitions, values computed by a Python expression, emails, or webhook tasks.
- Flow, Studio, and the automation engine are not planned.

**Email**

- Karat sends email through SMTP with a user name and password. It does not receive email, and accounts with OAuth or Frappe
  Mail do not work.
- The mail server needs a valid certificate. If it uses your own certificate authority, add that to the system store or set
  `SSL_CERT_FILE`.
- An email that you write from a document is sent by a scheduled job, within four minutes, as in Frappe.
- Email digests, document follow emails, reports by email, and similar scheduled mail are not sent.

**Reports and print**

- Prepared Reports, Custom Reports, extra columns in a report, export in the background, printing a report, and most built-in
  script reports do not work.
- Printing works as an HTML page that you print from the browser. PDF, the Print Format Builder, and raw printing do not work.
  Your own Jinja print formats work as long as they use the tested part of Jinja and of the Frappe functions.

**Login and website**

- Two-factor authentication, social login, LDAP, and OAuth (as a provider, and with bearer tokens) do not work. Password login
  and API keys do.
- There is no public website: only the login page, the Desk, the account page, password reset, and print pages. Web Pages, Web
  Forms, portal pages, and website themes are not planned.

**Operations**

- `migrate` cannot upgrade a site from an older Frappe version, because those patches are Python.
- MariaDB is the only database. Karat refuses to connect when `db_ssl_ca`, `db_ssl_cert`, or `db_ssl_key` is set, instead of
  connecting without encryption. Read replicas are not supported.
- Old log entries, such as the Error Log, are not deleted automatically.
- There are no packages, container images, or service files yet.

The complete list, with the affected code, is in [docs/stubs.md](docs/stubs.md) (in Indonesian).

## Development

Work on Karat itself needs a real Frappe v16.63.1 to compare with. The repository builds one in Docker and calls it the
"oracle". Karat then runs next to it, with its own database and Redis, on a copy of the same sample data.

### Development requirements

In addition to the [requirements above](#requirements):

- Docker with Compose v2, GNU Make, Python 3, `curl`, `rsync`, and `bc`
- Node.js 22 or later, only for the Playwright tests
- About 25 GB of free disk space for the Docker images and a debug build
- Free local ports: 8020 (oracle), 3320 (MariaDB), 6320 (Redis), and 8021 (Karat)

You do not need your own MariaDB and Redis for this: both run in Docker.

### Set up and run

```sh
make upstream TAG=v16.63.1            # Frappe source in reference/, needed by the tests
make oracle-up                        # build and start the oracle; the first run takes a while
make karat-env                        # copy Desk files and app sources, create the karat_dev database, write var/sites
ALLOW_KARAT_DEV=1 cargo run --release -p karat-cli -- dev
```

Open <http://karat.localhost:8021> and log in as `Administrator` with password `admin`. The oracle runs at
<http://oracle.localhost:8020> with the same login, so you can compare the two. The MariaDB super user is `root` with password
`karat-oracle`. These passwords are for local development. Do not expose this setup to a network.

The test tools also use the `karat_dev` database, so `karat dev`, `karat worker`, and `karat schedule` refuse to run on it
without `ALLOW_KARAT_DEV=1`.

`make oracle-down` stops the oracle and keeps its data. `FORCE=1 make karat-env` resets the Karat database to the sample data.

### Test

```sh
make check                   # rustfmt, clippy -D warnings, tests
make difftest                # compare the oracle and Karat over scenarios/
make ci-full                 # full local CI
```

`make help` lists all targets. [CLAUDE.md](CLAUDE.md) documents the commands and their environment.

## License

Karat is licensed under the [MIT License](LICENSE). Third-party notices, including the Frappe Framework MIT license,
are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
