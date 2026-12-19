  // Spliced into surface.js's closure for the example harness only, to read what the overlay is drawing; a page's
  // script never gets it.
  const probe = {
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
