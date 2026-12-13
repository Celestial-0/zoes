package proto

import "testing"

func init() {
	serverGolden["host_links_list"] = DirectLinkList{Type: "host.links.list", Links: []DirectLink{{ID: "link-one", SourceID: "vps", TargetID: "build-box", Enabled: true, LastUsed: 1790000000000}, {ID: "link-two", SourceID: "vps", TargetID: "gpu", Enabled: false, LastUsed: 1780000000000}}}
	serverGolden["host_links_configured"] = DirectLinkConfigured{Type: "host.links.configured", ID: "key1", PublicKey: "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILinkPublicKey"}
}

func TestDirectLinksRefuseTheMacSelfLinksAndUnsafeIds(t *testing.T) {
	for _, raw := range []string{
		`{"type":"host.links.set","id":"x","sourceId":"","targetId":"vps","enabled":true}`,
		`{"type":"host.links.set","id":"x","sourceId":"vps","targetId":"vps","enabled":true}`,
		`{"type":"host.links.set","id":"x","sourceId":"vps","targetId":"../mac","enabled":true}`,
		`{"type":"host.links.set","id":"x","sourceId":"vps","targetId":"build-box","enabled":null}`,
		`{"type":"host.links.configure","id":"x","config":{"action":"exec","id":"link-one","sourceId":"vps","targetId":"build-box"}}`,
	} {
		if _, err := DecodeClient([]byte(raw)); err == nil {
			t.Fatal(raw)
		}
	}
}
