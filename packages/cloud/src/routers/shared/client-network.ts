/** An IPv6 address as its /64, since one customer holds a whole /64. */
export function clientNetwork(ip: string | undefined): string | null {
	if (!ip) return null;
	if (!ip.includes(":") || ip.includes(".")) return ip;
	const [head = "", tail] = ip.split("::");
	const left = head.split(":").filter(Boolean);
	const right = (tail ?? "").split(":").filter(Boolean);
	const groups = [...left, ...Array<string>(Math.max(0, 8 - left.length - right.length)).fill("0"), ...right];
	return `${groups.slice(0, 4).map((g) => parseInt(g, 16).toString(16)).join(":")}::/64`;
}
