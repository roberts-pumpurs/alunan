package main

import (
	"bufio"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"time"
)

func main() {
	if len(os.Args) != 2 || !fetch(os.Args[1]) {
		os.Exit(2)
	}
}

func fetch(address string) bool {
	deadline := time.Now().Add(1500 * time.Millisecond)
	conn, err := net.DialTimeout("tcp", address, time.Until(deadline))
	if err != nil {
		return false
	}
	defer conn.Close()

	if err := conn.SetDeadline(deadline); err != nil {
		return false
	}
	if _, err := fmt.Fprintf(conn, "GET / HTTP/1.1\r\nHost: %s\r\n\r\n", address); err != nil {
		return false
	}

	resp, err := http.ReadResponse(bufio.NewReader(conn), nil)
	if err != nil || resp.StatusCode != http.StatusOK || resp.ContentLength < 0 {
		return false
	}
	if err := conn.SetReadDeadline(time.Time{}); err != nil {
		return false
	}
	_, err = io.CopyN(os.Stdout, resp.Body, resp.ContentLength)
	return err == nil
}
