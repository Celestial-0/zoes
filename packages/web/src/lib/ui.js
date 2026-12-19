// Astro's door to the kit in public/ui, so pages render it at build time: `<Fragment set:html={sidebar({...})} />`.
import solarized from "../../../desktop/themes/solarized-light.json" with { type: "json" };

export * from "../../public/ui/kit.js";
export * as fixture from "../../public/ui/fixture.js";

const { colors } = solarized;
export const solarizedLight = {
	...Object.fromEntries(Object.entries(colors).map(([key, value]) => [`--z-${key.replaceAll(".", "-")}`, value])),
	"--z-accent": solarized.accent,
	"--z-nav": colors.sidebar,
	"--z-on-text": colors["text.on"],
	"--z-primary": colors.text,
	"--z-on-primary": colors["text.on"],
	"--z-composer": "white",
	"--z-bubble": colors["chat.bubble"],
	"--z-diff-add-bg": colors["diff.added.bg"],
	"--z-diff-del-bg": colors["diff.removed.bg"],
	"--z-diff-add-word": colors["diff.added.word"],
	"--z-diff-del-word": colors["diff.removed.word"],
};
