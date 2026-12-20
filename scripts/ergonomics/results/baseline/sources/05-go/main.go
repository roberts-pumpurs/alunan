package main

import (
	"bufio"
	"fmt"
	"io"
	"net"
	"os"
)

func start(address, job string) net.Conn {
	conn, err := net.Dial("tcp", address)
	if err != nil {
		os.Exit(2)
	}
	if _, err := io.WriteString(conn, job+"\n"); err != nil {
		os.Exit(2)
	}
	return conn
}

func requireOK(conn net.Conn) {
	reply, err := bufio.NewReader(conn).ReadString('\n')
	conn.Close()
	if err != nil || reply != "ok\n" {
		os.Exit(2)
	}
}

func main() {
	if len(os.Args) != 2 {
		os.Exit(2)
	}
	address := os.Args[1]
	a := start(address, "a")
	b := start(address, "b")
	requireOK(a)
	requireOK(b)
	requireOK(start(address, "c"))
	fmt.Println("ok")
}
