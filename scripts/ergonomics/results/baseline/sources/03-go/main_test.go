package main

import (
	"context"
	"io"
	"os/exec"
	"strings"
	"testing"
	"time"
)

// Build ./solution as described in BUILD.md before running go test main_test.go.
func TestEndOfStream(t *testing.T) {
	payload := strings.Repeat("\xff\n\x00a", 256)
	for _, tc := range []struct {
		name, input, output string
		status              int
	}{
		{"empty stream", "", "", 0},
		{"empty records", strings.Repeat("\x00\x00", 64), strings.Repeat("\n", 64), 0},
		{"maximum payload", "\x04\x00" + payload, payload + "\n", 0},
		{"short length", "\x00\x01a\x00", "a\n", 2},
		{"missing payload", "\x00\x01a\x00\x02", "a\n", 2},
		{"short payload", "\x00\x01a\x00\x02b", "a\n", 2},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cmd := exec.Command("./solution")
			cmd.Stdin = strings.NewReader(tc.input)
			out, err := cmd.Output()
			if cmd.ProcessState == nil || cmd.ProcessState.ExitCode() != tc.status || string(out) != tc.output {
				t.Fatalf("got %q, %v, want %q, exit %d", out, err, tc.output, tc.status)
			}
		})
	}
}

func TestOutputBeforeNextRecord(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, "./solution")
	in, err := cmd.StdinPipe()
	if err != nil {
		t.Fatal(err)
	}
	out, err := cmd.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	for _, payload := range []string{"a\x00b", "", "ok"} {
		for _, b := range []byte("\x00" + string(byte(len(payload))) + payload) {
			if _, err := in.Write([]byte{b}); err != nil {
				t.Fatal(err)
			}
		}
		got := make([]byte, len(payload)+1)
		if _, err := io.ReadFull(out, got); err != nil || string(got) != payload+"\n" {
			t.Fatalf("got %q, %v, want %q before next record", got, err, payload+"\n")
		}
	}
	in.Close()
	if err := cmd.Wait(); err != nil {
		t.Fatal(err)
	}
}
