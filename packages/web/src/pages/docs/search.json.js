import { PAGES } from "./_nav.js";

const sources = import.meta.glob("./*.astro", { query: "?raw", import: "default", eager: true });

const decode = (s) => s.replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&amp;/g, "&");
const text = (html) => decode(html.replace(/<[^>]+>/g, " ")).replace(/\s+/g, " ").trim();

export const GET = () => {
	const index = PAGES.map(({ href, title, group }) => {
		const file = href === "/docs/" ? "./index.astro" : `./${href.slice("/docs/".length)}.astro`;
		const article = sources[file].match(/<article>([\s\S]*)<\/article>/)[1];
		const headings = [...article.matchAll(/<h([23])([^>]*)>([\s\S]*?)<\/h\1>/g)]
			.map((m) => ({ id: m[2].match(/id="([^"]+)"/)?.[1], text: text(m[3]) }))
			.filter((h) => h.id);
		return { href, title, group, headings, text: text(article.replace(/<pre[\s\S]*?<\/pre>/g, " ")) };
	});
	return new Response(JSON.stringify(index), { headers: { "Content-Type": "application/json" } });
};
