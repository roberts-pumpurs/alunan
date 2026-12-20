package main

import (
	"bytes"
	"io"
	"net"
	"testing"
	"time"
)

func TestBroadcast(t *testing.T) {
	update := bytes.Repeat([]byte{0, '+', 0xff, '\n'}, 4<<20)
	for _, tc := range []struct {
		name   string
		data   []byte
		active int
	}{
		{"empty", nil, 0},
		{"first paused", update, 1},
		{"second paused", update, 0},
	} {
		t.Run(tc.name, func(t *testing.T) {
			listener, err := net.Listen("tcp", "127.0.0.1:0")
			if err != nil {
				t.Fatal(err)
			}
			defer listener.Close()
			done := make(chan error, 1)
			go func() {
				done <- broadcast(listener, bytes.NewReader(tc.data))
			}()

			var clients [2]net.Conn
			for i := range clients {
				conn, err := net.Dial("tcp", listener.Addr().String())
				if err != nil {
					t.Fatal(err)
				}
				defer conn.Close()
				conn.SetReadDeadline(time.Now().Add(10 * time.Second))
				clients[i] = conn
				var greeting [1]byte
				if _, err := io.ReadFull(conn, greeting[:]); err != nil || greeting[0] != '+' {
					t.Fatalf("client %d greeting %q, error %v", i, greeting, err)
				}
			}

			for _, i := range []int{tc.active, 1 - tc.active} {
				got, err := io.ReadAll(clients[i])
				if err != nil || !bytes.Equal(got, tc.data) {
					t.Fatalf("client %d received %d bytes, error %v, expected %d matching bytes", i, len(got), err, len(tc.data))
				}
			}
			if err := <-done; err != nil {
				t.Fatal(err)
			}
		})
	}
}
