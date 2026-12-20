package main

import (
	"context"
	"fmt"
	"io"
	"net"
	"os/exec"
	"testing"
	"time"
)

func listen(t *testing.T) *net.TCPListener {
	t.Helper()
	l, err := net.ListenTCP("tcp4", &net.TCPAddr{IP: net.IPv4(127, 0, 0, 1)})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { l.Close() })
	return l
}

func start(t *testing.T) (net.Conn, io.Reader, *exec.Cmd) {
	t.Helper()
	l := listen(t)
	addr := l.Addr().String()
	ctx, cancel := context.WithTimeout(context.Background(), 4*time.Second)
	t.Cleanup(cancel)
	cmd := exec.CommandContext(ctx, "./solution", addr)
	out, err := cmd.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	l.SetDeadline(time.Now().Add(time.Second))
	c, err := l.Accept()
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { c.Close() })
	want := "GET / HTTP/1.1\r\nHost: " + addr + "\r\n\r\n"
	checkBytes(t, c, want)
	return c, out, cmd
}

func checkBytes(t *testing.T, r io.Reader, want string) {
	t.Helper()
	got := make([]byte, len(want))
	if _, err := io.ReadFull(r, got); err != nil || string(got) != want {
		t.Fatalf("got %q, err %v, want %q", got, err, want)
	}
}

func checkExit(t *testing.T, out io.Reader, cmd *exec.Cmd, code int) {
	t.Helper()
	rest, err := io.ReadAll(out)
	if err != nil || len(rest) != 0 {
		t.Fatalf("extra stdout %q, err %v", rest, err)
	}
	err = cmd.Wait()
	if cmd.ProcessState.ExitCode() != code {
		t.Fatalf("want exit %d, got %v", code, err)
	}
}

func TestStream(t *testing.T) {
	c, out, cmd := start(t)
	fmt.Fprint(c, "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nblue")
	checkBytes(t, out, "blue")
	time.Sleep(1700 * time.Millisecond)
	fmt.Fprint(c, " sky\nexcess")
	checkBytes(t, out, " sky\n")
	checkExit(t, out, cmd, 0)
}

func TestRedirect(t *testing.T) {
	target := listen(t)
	c, out, cmd := start(t)
	fmt.Fprintf(c, "HTTP/1.1 302 Found\r\nLocation: http://%s/\r\nContent-Length: 42\r\n\r\n", target.Addr())
	checkExit(t, out, cmd, 2)
	target.SetDeadline(time.Now().Add(50 * time.Millisecond))
	if _, err := target.Accept(); err == nil || !err.(net.Error).Timeout() {
		t.Fatalf("redirect accept returned %v", err)
	}
}

func TestStall(t *testing.T) {
	begin := time.Now()
	_, out, cmd := start(t)
	checkExit(t, out, cmd, 2)
	if time.Since(begin) > 2*time.Second {
		t.Fatal("header timeout too late")
	}
}

func TestEmpty(t *testing.T) {
	c, out, cmd := start(t)
	fmt.Fprint(c, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
	checkExit(t, out, cmd, 0)
}
