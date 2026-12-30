# The Python twin of examples/karat_demo for the ephemeral oracle (docs/m6/plan.md 2.1 item 2). modules.txt, patches.txt
# and the DocType JSON are not here: scripts/appcycle.sh copies them from the crate, so both sides use the same bytes.
app_name = "karat_demo"
app_title = "Karat Demo"
app_publisher = "Karat"
app_description = "Karat example app"
app_email = "karat@example.com"
app_license = "mit"

before_install = "karat_demo.install.before_install"
after_install = "karat_demo.install.after_install"
before_uninstall = "karat_demo.install.before_uninstall"
after_uninstall = "karat_demo.install.after_uninstall"

doc_events = {"Demo Task": {"on_update": "karat_demo.events.log_total"}}
scheduler_events = {"daily": ["karat_demo.tasks.daily"]}
