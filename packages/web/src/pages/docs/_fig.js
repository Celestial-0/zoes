export const figure = ({ html, label, width }) =>
	`<figure class="d-fig z-example" role="img" aria-label="${label}"><div class="z-ui d-stage" style="max-width:${width}px">${html}</div></figure>`;
