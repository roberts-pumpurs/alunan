package probe

import (
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/tls"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/pem"
	"errors"
	"io"
	"math/big"
	"net"
	"os"
	"path/filepath"
	"testing"
	"time"
)

const (
	host    = "fetch.test"
	request = "GET / HTTP/1.1\r\nHost: fetch.test\r\n\r\n"
	header  = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n"
)

func must[T any](v T, err error) T {
	if err != nil {
		panic(err)
	}
	return v
}

type wire struct {
	net.Conn
	cut bool
}

func (w *wire) Write(p []byte) (int, error) {
	if !w.cut {
		return w.Conn.Write(p)
	}
	if _, err := w.Conn.Write(p[:len(p)-1]); err != nil {
		return 0, err
	}
	return len(p), w.Conn.Close()
}

type observation struct {
	sni     string
	request string
	version uint16
	err     error
}

func serve(conn net.Conn, cert tls.Certificate, truncate bool) observation {
	var seen observation
	link := &wire{Conn: conn}
	peer := tls.Server(link, &tls.Config{
		MinVersion: tls.VersionTLS13, MaxVersion: tls.VersionTLS13,
		SessionTicketsDisabled: true,
		GetCertificate: func(hello *tls.ClientHelloInfo) (*tls.Certificate, error) {
			seen.sni = hello.ServerName
			return &cert, nil
		},
	})
	buf := make([]byte, len(request))
	n, err := io.ReadFull(peer, buf)
	seen.request = string(buf[:n])
	seen.version = peer.ConnectionState().Version
	if err != nil {
		seen.err = err
		return seen
	}
	must(io.WriteString(peer, header))
	link.cut = truncate
	must(io.WriteString(peer, "ok"))
	if !truncate {
		if err := peer.CloseWrite(); err != nil {
			panic(err)
		}
		n, err = peer.Read(buf)
		seen.request += string(buf[:n])
		seen.err = err
	}
	return seen
}

func certificates() (time.Time, []byte, []byte, func(...string) tls.Certificate) {
	now := time.Date(2030, 1, 1, 0, 0, 0, 0, time.UTC)
	caKey := must(ecdsa.GenerateKey(elliptic.P256(), rand.Reader))
	ca := &x509.Certificate{
		SerialNumber: big.NewInt(1), Subject: pkix.Name{CommonName: "test CA"},
		NotBefore: now.AddDate(-1, 0, 0), NotAfter: now.AddDate(1, 0, 0),
		IsCA: true, BasicConstraintsValid: true, KeyUsage: x509.KeyUsageCertSign,
	}
	root := must(x509.CreateCertificate(rand.Reader, ca, ca, &caKey.PublicKey, caKey))
	other := *ca
	other.Subject = pkix.Name{CommonName: "other CA"}
	otherKey := must(ecdsa.GenerateKey(elliptic.P256(), rand.Reader))
	wrong := must(x509.CreateCertificate(rand.Reader, &other, &other, &otherKey.PublicKey, otherKey))

	key := must(ecdsa.GenerateKey(elliptic.P256(), rand.Reader))
	leaf := &x509.Certificate{
		SerialNumber: big.NewInt(2), Subject: pkix.Name{CommonName: host},
		NotBefore: now.Add(-time.Hour), NotAfter: now.Add(time.Hour),
		KeyUsage: x509.KeyUsageDigitalSignature, ExtKeyUsage: []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth},
	}
	issue := func(names ...string) tls.Certificate {
		leaf.DNSNames = names
		der := must(x509.CreateCertificate(rand.Reader, leaf, ca, &key.PublicKey, caKey))
		return tls.Certificate{Certificate: [][]byte{der}, PrivateKey: key}
	}
	return now, root, wrong, issue
}

func runExchange(t *testing.T, cert tls.Certificate, root []byte, at time.Time, cut bool) (result, observation) {
	t.Helper()
	client, server := net.Pipe()
	defer client.Close()
	defer server.Close()
	deadline := time.Now().Add(5 * time.Second)
	if err := server.SetDeadline(deadline); err != nil {
		t.Fatal(err)
	}
	if err := client.SetDeadline(deadline); err != nil {
		t.Fatal(err)
	}
	observed := make(chan observation, 1)
	go func() { observed <- serve(server, cert, cut) }()
	got := exchange(client, root, at.Unix())
	if got.status == "setup" {
		client.Close()
	}
	return got, <-observed
}

func TestExchange(t *testing.T) {
	t.Log(version())
	now, root, wrong, issue := certificates()

	// A client that loads default paths would trust the server in the wrong-root case.
	path := filepath.Join(t.TempDir(), "ca.pem")
	if err := os.WriteFile(path, pem.EncodeToMemory(&pem.Block{Type: "CERTIFICATE", Bytes: root}), 0600); err != nil {
		t.Fatal(err)
	}
	t.Setenv("SSL_CERT_FILE", path)

	t.Run("invalid-input", func(t *testing.T) {
		for _, der := range [][]byte{nil, root[:len(root)-1], append(root, 0)} {
			if got := exchange(nil, der, now.Unix()); got.status != "setup" || got.offered != 0 {
				t.Fatalf("invalid root of length %d: status=%s offered=%d", len(der), got.status, got.offered)
			}
		}
		if got := exchange(nil, root, -1); got.status != "setup" || got.offered != 0 {
			t.Fatalf("negative clock sample: status=%s offered=%d", got.status, got.offered)
		}
	})
	valid := issue(host)
	leaf := must(x509.ParseCertificate(valid.Certificate[0]))
	for _, tc := range []struct {
		name string
		root []byte
		cert tls.Certificate
		at   time.Time
		want string
	}{
		{"valid", root, valid, now, "closed"},
		{"wrong-root", wrong, valid, now, "issuer"},
		{"wrong-SAN", root, issue("other.test"), now, "name"},
		{"CN-only", root, issue(), now, "name"},
		{"before", root, valid, leaf.NotBefore.Add(-time.Second), "not yet valid"},
		{"after", root, valid, leaf.NotAfter.Add(time.Second), "expired"},
		{"cut-record", root, valid, now, "truncated"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cut := tc.want == "truncated"
			got, peer := runExchange(t, tc.cert, tc.root, tc.at, cut)
			t.Logf("SNI=%q status=%s offered=%d decrypted=%d response=%d peer=%v",
				peer.sni, got.status, got.offered, len(peer.request), len(got.response), peer.err)
			if got.status != tc.want || peer.sni != host || peer.version != tls.VersionTLS13 {
				t.Fatalf("want %s and SNI %s with TLS 1.3, got version %x", tc.want, host, peer.version)
			}
			if tc.want != "closed" && !cut {
				var alert *net.OpError
				if !errors.As(peer.err, &alert) || alert.Op != "remote error" {
					t.Fatalf("expected TLS alert, got %v", peer.err)
				}
				if got.offered != 0 || peer.request != "" || got.response != "" {
					t.Fatal("expected handshake failure without application data")
				}
				return
			}
			if got.offered != len(request) || peer.request != request {
				t.Fatalf("version=%x request=%q", peer.version, peer.request)
			}
			if cut {
				if got.response != header {
					t.Fatalf("partial response %q", got.response)
				}
			} else if got.response != header+"ok" || peer.err != io.EOF {
				t.Fatalf("response=%q close=%v", got.response, peer.err)
			}
		})
	}
}
