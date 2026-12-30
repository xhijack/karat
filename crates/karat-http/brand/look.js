// Karat look chooser in Desk: Graphite or White Paper (DEV-122, docs/design-system.md). The cards sit below Frappe's
// own light and dark cards, in the Switch Theme dialog and in Settings > Appearance.
(() => {
	const LOOKS = [
		{
			name: "graphite",
			label: "Graphite",
			side: "#29292c",
			active: "#414146",
			text: "#a3a3a7",
			on: "#ffffff",
			tick: "#f07d42",
			bench: "#f2f2f3",
			tab: "#e5e5e7",
			line: "#cfcfd2",
			accent: "#b7410e",
		},
		{
			name: "paper",
			label: "White Paper",
			side: "#f3f4f6",
			active: "#ffffff",
			text: "#adb5c0",
			on: "#1068ed",
			tick: "none",
			bench: "#f3f4f6",
			tab: "#e6e8ec",
			line: "#d1d7df",
			accent: "#1068ed",
		},
	];
	const link = document.querySelector('link[rel="stylesheet"][href*="/assets/karat/css/"]');
	const current = LOOKS.find((look) => link?.getAttribute("href").includes(`/css/${look.name}.css`));
	if (!current || !frappe.ui?.ThemeSwitcher) return;

	// Small picture with fixed colours: the card of a look does not follow the look in use. Its width follows the card
	// without scaling the content; the button sticks to the right through the inner `svg`.
	const preview = ({ side, active, text, on, tick, bench, tab, line, accent }) => `
		<div class="theme-card-preview">
			<svg width="100%" height="96" aria-hidden="true">
				<rect fill="${side}" width="100%" height="96"/>
				<rect fill="${bench}" x="76" width="100%" height="96" rx="7"/>
				<rect fill="${accent}" x="5" y="6" width="9" height="9" rx="2.5"/>
				<path fill="${text}" d="M7 24h5v4H7zM7 36h5v4H7zM7 48h5v4H7zM24 9h24v3H24zM28 24h28v3H28zM28 48h34v3H28zM28 60h22v3H28z"/>
				<rect fill="${active}" x="23" y="32" width="47" height="11" rx="3"/>
				<rect fill="${tick}" x="19" y="34" width="2" height="7" rx="1"/>
				<rect fill="${on}" x="28" y="36" width="22" height="3"/>
				<rect fill="#808086" x="86" y="8" width="36" height="5" rx="1.5"/>
				<svg x="100%" style="overflow: visible"><rect fill="${accent}" x="-36" y="6" width="28" height="9" rx="3"/></svg>
				<path fill="${tab}" d="M124 33l2-8q.6-2 2.6-2h20q2 0 2.6 2l2 8zM156 33l2-8q.6-2 2.6-2h16q2 0 2.6 2l2 8z"/>
				<rect fill="#fff" stroke="${line}" x="86.5" y="32.5" width="100%" height="90" rx="5"/>
				<path fill="#fff" stroke="${line}" d="M92 33.5l2-9.5q.6-2 2.6-2h20q2 0 2.6 2l2 9.5"/>
				<path fill="${text}" d="M99 27h15v2H99zM96 42h18v2H96zM146 42h22v2H146zM96 66h24v2H96zM146 66h16v2H146z"/>
				<path fill="none" stroke="${line}" d="M98 47.5h36q2 0 2 2v5q0 2-2 2H98q-2 0-2-2v-5q0-2 2-2zM148 47.5h36q2 0 2 2v5q0 2-2 2h-36q-2 0-2-2v-5q0-2 2-2zM98 71.5h36q2 0 2 2v5q0 2-2 2H98q-2 0-2-2v-5q0-2 2-2zM148 71.5h36q2 0 2 2v5q0 2-2 2h-36q-2 0-2-2v-5q0-2 2-2z"/>
			</svg>
		</div>`;

	const unsaved = () =>
		Object.values(window.locals || {}).some((docs) => Object.values(docs || {}).some((doc) => doc?.__unsaved));

	async function choose(look) {
		await frappe.xcall(
			"frappe.core.doctype.session_default_settings.session_default_settings.set_session_default_values",
			{ default_values: { karat_look: look.name } }
		);
		// Vue panels load their styles once when mounted, so the new look applies fully after a page reload.
		if (unsaved()) {
			frappe.show_alert(__("Save your changes, then reload the page to see the new theme."), 7);
		} else {
			window.location.reload();
		}
	}

	frappe.ui.ThemeSwitcher = class extends frappe.ui.ThemeSwitcher {
		render() {
			super.render();
			const $row = $('<div class="theme-grid" style="margin-top: 12px"></div>').insertAfter(this.body);
			for (const look of LOOKS) {
				const selected = look === current;
				const $card = $(`
					<div class="theme-card-wrapper${selected ? " selected" : ""}">
						<button type="button" class="theme-card" aria-pressed="${selected}">
							${preview(look)}
							<div class="theme-card-footer">
								<span class="theme-card-label">${look.label}</span>
								<span class="theme-card-radio"></span>
							</div>
						</button>
					</div>
				`).appendTo($row);
				$card.on("click", () => {
					if ($card.hasClass("selected")) return;
					$row.children().removeClass("selected");
					$card.addClass("selected");
					choose(look);
				});
			}
		}
	};
})();
