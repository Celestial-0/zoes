# Zoes web redesign · Final state

The landing page, docs, blog, alternatives and legal pages share the site shell in `packages/web`. Geist and Geist Mono are self-hosted in `public/fonts/`, alongside Instrument Serif Italic for “into orbit.”

## Landing page

The hero pairs a live desktop window and iPhone with a blueprint grid over a dusk skyline. The copy, grid markers and labels follow the site column. Terrain sits at the bottom. The hero fills the screen below the nav and scrolls internally when the devices need more room. The glow and noise restrictions are waived for this scene.

Ten interactive demos lead to downloads, the FAQ and the closing orbit. The hero and demos respect reduced motion and pause offscreen.

## Component kit

`public/ui/` draws the desktop and iOS interfaces from source. `kit.js` and `kit.css` include the new `automations`, `delegated`, `handoff` and `push` file pairs. The updated `phone.js` and `phone.css` cover the project strip, sessions, chat and approval controls. `examples.css` handles responsive examples.

Astro imports the kit through `src/lib/ui.js`. The gallery at `/kit` is noindex and excluded from the sitemap.

## Ownership and frozen files (historical)

During implementation, W1 owned the hero, W2 the landing demos, W3 docs and W4 the blog. The shared shell, kit and other frozen files were reserved for integration. Those restrictions ended with integration.
