package main

import "testing"

func TestExport(t *testing.T) {
	for _, test := range []struct {
		input string
		want  string
	}{
		{`[]`, "id,title\n"},
		{`[{"title":"","id":65535},{"id":0,"owner":"a","title":"a,b\"c\\d\r\n\u0045"}]`,
			"id,title\n65535,\"\"\n0,\"a,b\"\"c\\d\r\nE\"\n"},
	} {
		got, ok := export([]byte(test.input))
		if !ok || got != test.want {
			t.Errorf("export(%s) = %q, %t, want %q, true", test.input, got, ok, test.want)
		}
	}
}

func TestInvalidIssueDiscardsEarlierRows(t *testing.T) {
	for _, issue := range []string{
		`{"title":"missing id"}`,
		`{"id":1}`,
		`{"id":-1,"title":"low"}`,
		`{"id":65536,"title":"high"}`,
		`{"id":1.5,"title":"fraction"}`,
		`{"id":"1","title":"string"}`,
		`{"id":null,"title":"null"}`,
		`{"id":1,"title":null}`,
		`{"id":1,"title":42}`,
		`{"id":1,"title":"\u0080"}`,
	} {
		input := `[{"id":1,"title":"valid"},` + issue + `]`
		if got, ok := export([]byte(input)); ok || got != "" {
			t.Errorf("export(%s) = %q, %t, want empty output and false", input, got, ok)
		}
	}
}
