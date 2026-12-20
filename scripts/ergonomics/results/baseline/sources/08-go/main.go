package main

import (
	"io"
	"log"
	"net"
	"os"
)

func main() {
	if len(os.Args) != 2 {
		log.Fatal("usage: solution 127.0.0.1:port")
	}
	listener, err := net.Listen("tcp", os.Args[1])
	if err != nil {
		log.Fatal(err)
	}
	if err := broadcast(listener, os.Stdin); err != nil {
		log.Fatal(err)
	}
}

func broadcast(listener net.Listener, input io.Reader) error {
	var clients [2]net.Conn
	for i := range clients {
		conn, err := listener.Accept()
		if err != nil {
			return err
		}
		clients[i] = conn
		if _, err := conn.Write([]byte("+")); err != nil {
			return err
		}
	}
	listener.Close()

	update, err := io.ReadAll(input)
	if err != nil {
		return err
	}

	done := make(chan error)
	for _, conn := range clients {
		go func(client net.Conn) {
			_, err := client.Write(update)
			client.Close()
			done <- err
		}(conn)
	}
	for range clients {
		if writeErr := <-done; writeErr != nil {
			err = writeErr
		}
	}
	return err
}
