package main

import (
	"encoding/json"
	"fmt"
	"io"
	"os"
	"strconv"
	"strings"
)

func export(input []byte) (string, bool) {
	var issues []map[string]json.RawMessage
	if err := json.Unmarshal(input, &issues); err != nil || issues == nil {
		return "", false
	}

	var out strings.Builder
	out.WriteString("id,title\n")
	for _, issue := range issues {
		id, err := strconv.Atoi(string(issue["id"]))
		if err != nil || id < 0 || id > 65535 {
			return "", false
		}

		var title *string
		if err := json.Unmarshal(issue["title"], &title); err != nil || title == nil {
			return "", false
		}
		for _, r := range *title {
			if r > 127 {
				return "", false
			}
		}

		fmt.Fprintf(&out, "%d,\"%s\"\n", id, strings.ReplaceAll(*title, `"`, `""`))
	}
	return out.String(), true
}

func main() {
	input, err := io.ReadAll(os.Stdin)
	if err != nil {
		os.Exit(2)
	}
	output, ok := export(input)
	if !ok {
		os.Exit(2)
	}
	if _, err := fmt.Print(output); err != nil {
		os.Exit(1)
	}
}
