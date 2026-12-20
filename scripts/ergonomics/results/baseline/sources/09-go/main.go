package main

import (
	"fmt"
	"os"
)

func main() {
	os.Exit(edit())
}

func edit() int {
	var action, title string
	var expected int
	if _, err := fmt.Scanf("%s %d %s\n", &action, &expected, &title); err != nil {
		return 1
	}
	if action != "allow" {
		return 3
	}

	issue, err := os.ReadFile("issue")
	if err != nil {
		return 1
	}
	var version int
	if _, err := fmt.Sscanf(string(issue), "%d", &version); err != nil {
		return 1
	}
	if version != expected {
		return 2
	}

	saved := fmt.Sprintf("%d %s\n", version+1, title)
	if err := os.WriteFile("issue", []byte(saved), 0644); err != nil {
		return 1
	}
	if _, err := fmt.Print(saved); err != nil {
		return 1
	}
	return 0
}
