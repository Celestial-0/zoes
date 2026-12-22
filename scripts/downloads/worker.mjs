const asset = /^\/v\d+\.\d+\.\d+(?:-[0-9A-Za-z.]+)?\/[a-zA-Z0-9][\w.-]*$/;

export default {
  async fetch(request) {
    const response = await fetch(request);
    if (response.status !== 404 || (request.method !== "GET" && request.method !== "HEAD")) return response;

    const { pathname } = new URL(request.url);
    if (!asset.test(pathname)) return response;
    return Response.redirect(`https://github.com/mingo023/zoes/releases/download${pathname}`, 302);
  },
};
