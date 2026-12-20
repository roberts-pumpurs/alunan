package main

import (
	"bufio"
	"bytes"
	"context"
	"net"
	"os/exec"
	"testing"
	"time"
)

// Build ./solution as described in BUILD.md before running these tests.
func TestSchedule(t *testing.T) {
	for _, tc := range []struct {
		order, failed string
	}{
		{"ba", ""},
		{"ab", ""},
		{"ba", "a"},
		{"ab", "b"},
		{"ba", "c"},
	} {
		t.Run(tc.order+"/fail="+tc.failed, func(t *testing.T) {
			server, err := net.ListenTCP("tcp4", &net.TCPAddr{IP: net.IPv4(127, 0, 0, 1)})
			if err != nil {
				t.Fatal(err)
			}
			defer server.Close()
			deadline := time.Now().Add(3 * time.Second)
			ctx, cancel := context.WithDeadline(context.Background(), deadline)
			defer cancel()
			cmd := exec.CommandContext(ctx, "./solution", server.Addr().String())
			var stdout bytes.Buffer
			cmd.Stdout = &stdout
			if err := cmd.Start(); err != nil {
				t.Fatal(err)
			}
			defer func() {
				if cmd.ProcessState == nil {
					cancel()
					cmd.Wait()
				}
			}()

			receive := func(job string) net.Conn {
				t.Helper()
				server.SetDeadline(deadline)
				conn, err := server.Accept()
				if err != nil {
					t.Fatal(err)
				}
				t.Cleanup(func() { conn.Close() })
				conn.SetDeadline(deadline)
				line, err := bufio.NewReader(conn).ReadString('\n')
				if err != nil || line != job+"\n" {
					t.Fatalf("want job %q, got %q with error %v", job, line, err)
				}
				return conn
			}
			expectNoJob := func() {
				t.Helper()
				server.SetDeadline(time.Now().Add(50 * time.Millisecond))
				conn, err := server.Accept()
				if err == nil {
					conn.Close()
					t.Fatal("unexpected connection")
				}
				if e, ok := err.(net.Error); !ok || !e.Timeout() {
					t.Fatal(err)
				}
			}
			reply := func(job string, conn net.Conn) {
				result := "ok\n"
				if job == tc.failed {
					result = "fail\n"
				}
				if _, err := conn.Write([]byte(result)); err != nil {
					t.Fatal(err)
				}
				conn.Close()
			}

			jobs := map[string]net.Conn{"a": receive("a"), "b": receive("b")}
			first, second := tc.order[:1], tc.order[1:]
			reply(first, jobs[first])
			expectNoJob()
			reply(second, jobs[second])
			if tc.failed != "a" && tc.failed != "b" {
				reply("c", receive("c"))
			}
			code, output := 0, "ok\n"
			if tc.failed != "" {
				code, output = 2, ""
			}
			err = cmd.Wait()
			if ctx.Err() != nil || cmd.ProcessState.ExitCode() != code || stdout.String() != output {
				t.Fatalf("exit %d, stdout %q, error %v", cmd.ProcessState.ExitCode(), stdout.String(), err)
			}
			expectNoJob()
		})
	}
}
