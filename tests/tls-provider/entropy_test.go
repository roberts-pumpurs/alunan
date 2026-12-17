//go:build entropy

package probe

import (
	"crypto/tls"
	"io"
	"os"
	"runtime"
	"testing"
)

func TestEntropy(t *testing.T) {
	// OpenSSL stores its error queue and child DRBGs on the calling thread.
	runtime.LockOSThread()
	defer runtime.UnlockOSThread()

	now, root, _, issue := certificates()
	cert := issue(host)
	mode := os.Getenv("ENTROPY_CASE")
	watchClient()
	defer stopWatching()
	switch mode {
	case "control", "reseed":
		if !seedPrimary() {
			t.Fatal("could not initialize primary DRBG with reseed interval 1")
		}
	case "initial":
	default:
		t.Fatal("run entropy.sh to isolate each case in a fresh process")
	}
	before, _ := entropyCalls()
	if mode != "control" {
		refuseEntropy()
	}
	got, peer := runExchange(t, cert, root, now, false)
	allowed, denied := entropyCalls()
	reseed := reseedFailed()
	t.Logf("%s %s seed=%d allowed=%d denied=%d reseed_error=%t status=%s offered=%d decrypted=%d peer=%v",
		version(), mode, before, allowed, denied, reseed, got.status, got.offered, len(peer.request), peer.err)
	if (before == 0) != (mode == "initial") || reseed != (mode == "reseed") {
		t.Fatal("unexpected initial seed or reseed result")
	}
	if mode == "control" {
		if allowed <= before || denied != 0 || got.status != "closed" || got.offered != len(request) ||
			peer.sni != host || peer.version != tls.VersionTLS13 || peer.request != request ||
			got.response != header+"ok" || peer.err != io.EOF {
			t.Fatal("expected a successful reseed and authenticated exchange")
		}
		return
	}
	if denied == 0 || allowed != before || got.status != "setup" || got.offered != 0 ||
		peer.request != "" || got.response != "" || peer.err != io.EOF {
		t.Fatal("expected entropy refusal to stop setup before any request")
	}
}
