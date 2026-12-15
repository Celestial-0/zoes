(function () {
	"use strict";

	var body = document.body;

	function el(tag, className, text) {
		var node = document.createElement(tag);
		if (className) node.className = className;
		if (text != null) node.textContent = text;
		return node;
	}

	/* Mobile drawer */
	function setupDrawer() {
		var button = document.querySelector(".d-menu");
		var side = document.getElementById("docs-nav");
		var scrim = document.querySelector(".d-scrim");
		if (!button || !side) return;
		var mobile = window.matchMedia("(max-width: 900px)");
		var covered = document.querySelectorAll(".d-main, .d-toc, .s-footer");

		function set(open) {
			body.toggleAttribute("data-docs-nav", open);
			button.setAttribute("aria-expanded", String(open));
			scrim.hidden = !open;
			for (var i = 0; i < covered.length; i++) covered[i].inert = open;
			if (open) (side.querySelector('[aria-current="page"]') || side.querySelector("input")).focus();
		}
		button.addEventListener("click", function () {
			set(!body.hasAttribute("data-docs-nav"));
		});
		scrim.addEventListener("click", function () {
			set(false);
			button.focus();
		});
		side.addEventListener("click", function (e) {
			if (mobile.matches && e.target.closest("a")) set(false);
		});
		document.addEventListener("keydown", function (e) {
			if (e.key === "Escape" && body.hasAttribute("data-docs-nav")) {
				set(false);
				button.focus();
			}
		});
		mobile.addEventListener("change", function (e) {
			if (!e.matches) set(false);
		});
	}

	/* On this page: marks the heading last scrolled past the top, or the last one at the page's end. */
	function setupSpy() {
		var toc = document.querySelector(".d-toc");
		if (!toc || toc.hidden) return;
		var links = toc.querySelectorAll("a[href^='#']");
		var headings = [];
		for (var i = 0; i < links.length; i++) headings.push(document.getElementById(links[i].getAttribute("href").slice(1)));
		var queued = false;

		function update() {
			queued = false;
			var line = parseFloat(getComputedStyle(document.documentElement).scrollPaddingTop) + 24;
			var at = 0;
			for (var i = 0; i < headings.length; i++) if (headings[i].getBoundingClientRect().top <= line) at = i;
			if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4) at = headings.length - 1;
			for (var j = 0; j < links.length; j++) {
				if (j === at) links[j].setAttribute("aria-current", "location");
				else links[j].removeAttribute("aria-current");
			}
			var link = links[at];
			var top = link.offsetTop;
			if (top < toc.scrollTop || top + link.offsetHeight > toc.scrollTop + toc.clientHeight) toc.scrollTop = top - toc.clientHeight / 2;
		}
		function queue() {
			if (queued) return;
			queued = true;
			requestAnimationFrame(update);
		}
		window.addEventListener("scroll", queue, { passive: true });
		window.addEventListener("resize", queue);
		update();
	}

	/* Copy buttons */
	function copyText(text) {
		if (navigator.clipboard && window.isSecureContext) {
			return navigator.clipboard.writeText(text).catch(function () {
				return copyWithTextarea(text);
			});
		}
		return copyWithTextarea(text);
	}

	// navigator.clipboard is missing on file:// and plain http, so fall back to a hidden textarea.
	function copyWithTextarea(text) {
		return new Promise(function (resolve, reject) {
			var area = el("textarea");
			area.value = text;
			area.setAttribute("readonly", "");
			area.style.cssText = "position:fixed;top:-1000px";
			body.appendChild(area);
			area.select();
			var ok = false;
			try {
				ok = document.execCommand("copy");
			} catch (err) {
				ok = false;
			}
			body.removeChild(area);
			if (ok) resolve();
			else reject(new Error("copy failed"));
		});
	}

	function setupCopy() {
		body.addEventListener("click", function (e) {
			var button = e.target.closest(".copy");
			if (!button) return;
			var pre = button.parentNode.querySelector("pre");
			var flash = function (label, state) {
				button.textContent = label;
				button.dataset.state = state;
				clearTimeout(button.timer);
				button.timer = setTimeout(function () {
					button.textContent = "Copy";
					delete button.dataset.state;
				}, 1600);
			};
			copyText(pre.innerText.replace(/\n$/, "")).then(
				function () {
					flash("Copied", "copied");
				},
				function () {
					flash("Copy failed", "failed");
				}
			);
		});
	}

	/* Search over the pages' titles, headings and text, from /docs/search.json */
	function setupSearch() {
		var input = document.getElementById("docs-search");
		var list = document.getElementById("docs-results");
		var side = document.getElementById("docs-nav");
		if (!input || !list) return;
		var pages = null;
		var loading = null;
		var selected = -1;

		function load() {
			if (!loading) {
				loading = fetch("/docs/search.json")
					.then(function (r) {
						return r.json();
					})
					.then(function (data) {
						pages = data.map(function (p) {
							p.lower = p.text.toLowerCase();
							return p;
						});
					})
					.catch(function () {
						loading = null;
					});
			}
			return loading;
		}

		function snippet(text, lower, term) {
			var at = lower.indexOf(term);
			if (at < 0) return text.slice(0, 90);
			var from = Math.max(0, at - 40);
			return (from ? "…" : "") + text.slice(from, at + 80) + "…";
		}

		function highlight(node, text, terms) {
			var re = new RegExp("(" + terms.map(function (t) { return t.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"); }).join("|") + ")", "ig");
			text.split(re).forEach(function (part, i) {
				node.appendChild(i % 2 ? el("mark", "", part) : document.createTextNode(part));
			});
		}

		function search(query) {
			var terms = query.toLowerCase().split(/\s+/).filter(Boolean);
			var hits = [];
			pages.forEach(function (p) {
				var title = p.title.toLowerCase();
				var score = 0;
				var heading = null;
				var all = terms.every(function (t) {
					var found = false;
					if (title.indexOf(t) >= 0) {
						score += 10;
						found = true;
					}
					for (var i = 0; i < p.headings.length; i++) {
						if (p.headings[i].text.toLowerCase().indexOf(t) >= 0) {
							score += 5;
							heading = heading || p.headings[i];
							found = true;
							break;
						}
					}
					if (p.lower.indexOf(t) >= 0) {
						score += 1;
						found = true;
					}
					return found;
				});
				if (all) hits.push({ page: p, score: score, heading: heading });
			});
			hits.sort(function (a, b) {
				return b.score - a.score;
			});
			return { terms: terms, hits: hits.slice(0, 8) };
		}

		function render() {
			var query = input.value.trim();
			list.textContent = "";
			selected = -1;
			list.hidden = !query;
			if (side) side.toggleAttribute("data-searching", !!query);
			if (!query || !pages) return;
			var result = search(query);
			if (!result.hits.length) {
				list.appendChild(el("li", "d-none", "No pages match “" + query + "”."));
				return;
			}
			result.hits.forEach(function (hit) {
				var li = el("li");
				var a = el("a");
				a.href = hit.page.href + (hit.heading ? "#" + hit.heading.id : "");
				var title = el("b");
				highlight(title, hit.page.title, result.terms);
				a.appendChild(title);
				var detail = el("small");
				highlight(detail, hit.heading ? hit.heading.text : snippet(hit.page.text, hit.page.lower, result.terms[0]), result.terms);
				a.appendChild(detail);
				li.appendChild(a);
				list.appendChild(li);
			});
		}

		function select(index) {
			var items = list.querySelectorAll("a");
			if (!items.length) return;
			selected = (index + items.length) % items.length;
			for (var i = 0; i < items.length; i++) items[i].setAttribute("aria-selected", String(i === selected));
			items[selected].scrollIntoView({ block: "nearest" });
		}

		input.addEventListener("focus", load);
		input.addEventListener("input", function () {
			load().then(render);
		});
		input.addEventListener("keydown", function (e) {
			if (e.key === "ArrowDown") {
				e.preventDefault();
				select(selected + 1);
			} else if (e.key === "ArrowUp") {
				e.preventDefault();
				select(selected - 1);
			} else if (e.key === "Enter") {
				var items = list.querySelectorAll("a");
				e.preventDefault();
				if (items.length) items[Math.max(selected, 0)].click();
			} else if (e.key === "Escape") {
				if (input.value) {
					input.value = "";
					render();
				} else {
					input.blur();
				}
			}
		});
		document.addEventListener("keydown", function (e) {
			var typing = /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement.tagName) || document.activeElement.isContentEditable;
			if ((e.key === "/" && !typing && !e.metaKey && !e.ctrlKey) || ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k")) {
				e.preventDefault();
				var menu = document.querySelector(".d-menu");
				if (menu.offsetParent && !body.hasAttribute("data-docs-nav")) menu.click();
				input.focus();
				input.select();
			}
		});
	}

	setupDrawer();
	setupSpy();
	setupCopy();
	setupSearch();
})();
