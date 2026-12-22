  // Spliced into surface.js's closure for the example harness only, to read what the overlay is drawing; a page's
  // script never gets it.
  const probe = {
    picked: () => {
      if (!root) return null;
      const seen = (node) => (getComputedStyle(node).display === 'none' ? null : (({ left, top, width, height }) => [left, top, width, height])(node.getBoundingClientRect()));
      return { selected: selected && selectorFor(selected), box: seen(picked), handles: [...picked.children].map(seen), badge: seen(badge), says: badge.textContent, hover: seen(box), scale };
    },
    arrow: () => (({ width, height }) => [width, height])(cursor.querySelector('svg').getBoundingClientRect()),
    state: () =>
      root && cursor.style.opacity === '1'
        ? {
            at,
            moveMs: parseFloat(getComputedStyle(cursor).transitionDuration) * 1000,
            easing: getComputedStyle(cursor).transitionTimingFunction,
            outlineMs: parseFloat(getComputedStyle(outline).transitionDuration) * 1000,
            label: bubble.textContent,
            bubble: (({ left, top, right, bottom }) => ({ left, top, right, bottom }))(bubble.getBoundingClientRect()),
            viewport: [innerWidth, innerHeight],
            drawn: (({ left, top }) => [left, top])(cursor.getBoundingClientRect()),
          }
        : null,
  };
