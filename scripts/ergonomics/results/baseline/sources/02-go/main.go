package main

import (
	"bufio"
	"fmt"
	"os"
	"sort"
)

func main() {
	input := bufio.NewReader(os.Stdin)
	totals := make(map[string]int)
	for {
		var key string
		var count int
		if _, err := fmt.Fscanf(input, "%s %d\n", &key, &count); err != nil {
			break
		}
		totals[key] += count
	}

	keys := make([]string, 0, len(totals))
	for key := range totals {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	for _, key := range keys {
		fmt.Println(key, totals[key])
	}
}
