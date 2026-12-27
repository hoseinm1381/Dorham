package kit

import (
	"encoding/json"
	"strings"
	"testing"
)

// legacyClone matches the original JSON round-trip reference behavior from commit e26cdfb3.
func legacyClone(m M) M { return Obj(Parse(JSON(m))) }

func TestCloneRegression1NilInsideSliceOfM(t *testing.T) {
	input := M{"items": []M{nil}}
	copied := Clone(input)
	got := JSON(copied)
	want := `{"items":[null]}`
	if got != want {
		t.Fatalf("Regression 1: JSON(Clone(M{\"items\": []M{nil}})) = %s, want %s", got, want)
	}
	if legacy := JSON(legacyClone(input)); got != legacy {
		t.Fatalf("differential mismatch: got %s, legacy %s", got, legacy)
	}
}

func TestCloneRegression2MutableTypesIsolation(t *testing.T) {
	// 1. map[string]string bidirectional mutation isolation.
	srcMap := map[string]string{"x": "old"}
	input := M{"nested": srcMap}
	copied := Clone(input)
	srcMap["x"] = "changed"
	if got := JSON(copied); got != `{"nested":{"x":"old"}}` {
		t.Fatalf("Regression 2 (map[string]string source->clone): got %s", got)
	}
	// Mutating clone must not affect source either.
	switch m := copied["nested"].(type) {
	case map[string]string:
		m["x"] = "clone-changed"
	case M:
		m["x"] = "clone-changed"
	default:
		t.Fatalf("unexpected cloned map type %T", copied["nested"])
	}
	if srcMap["x"] != "changed" {
		t.Fatalf("Regression 2 (map[string]string clone->source): source mutated to %q", srcMap["x"])
	}

	// 2. Typed map[string]int isolation.
	intMap := map[string]int{"count": 1}
	input2 := M{"counts": intMap}
	copied2 := Clone(input2)
	intMap["count"] = 999
	if got := JSON(copied2); got != `{"counts":{"count":1}}` {
		t.Fatalf("Regression 2 (map[string]int): got %s", got)
	}

	// 3. Typed slice []int isolation.
	nums := []int{1, 2, 3}
	input3 := M{"nums": nums}
	copied3 := Clone(input3)
	nums[0] = 999
	if got := JSON(copied3); got != `{"nums":[1,2,3]}` {
		t.Fatalf("Regression 2 ([]int): got %s", got)
	}

	// 4. Pointer value isolation.
	v := "original"
	input4 := M{"ptr": &v}
	copied4 := Clone(input4)
	v = "mutated"
	if got := JSON(copied4); got != `{"ptr":"original"}` {
		t.Fatalf("Regression 2 (*string): got %s", got)
	}

	// 5. Struct containing mutable slice/map isolation.
	type payload struct {
		Tags []string          `json:"tags"`
		Meta map[string]string `json:"meta"`
	}
	p := payload{Tags: []string{"a"}, Meta: map[string]string{"k": "v"}}
	input5 := M{"p": p}
	copied5 := Clone(input5)
	p.Tags[0] = "changed"
	p.Meta["k"] = "changed"
	if got := JSON(copied5); got != `{"p":{"meta":{"k":"v"},"tags":["a"]}}` {
		t.Fatalf("Regression 2 (struct with mutable fields): got %s", got)
	}
}

func TestCloneDifferentialAgainstLegacyJSON(t *testing.T) {
	strVal := "hello"
	var nilStr *string
	var nilM M
	var nilAnySlice []any
	var nilMSlice []M
	var nilStrSlice []string
	var nilStrMap map[string]string

	cases := []struct {
		name  string
		input M
	}{
		{"nil_top_level", nil},
		{"empty_top_level", M{}},
		{"null_vs_missing_vs_empty", M{
			"explicitNull": nil,
			"nilMap":       nilM,
			"emptyMap":     M{},
			"nilAnySlice":  nilAnySlice,
			"emptyAny":     []any{},
			"nilMSlice":    nilMSlice,
			"emptyMSlice":  []M{},
			"nilStrSlice":  nilStrSlice,
			"emptyStr":     []string{},
			"nilStrMap":    nilStrMap,
			"emptyStrMap":  map[string]string{},
		}},
		{"slice_of_M_with_nils", M{"items": []M{nil, {}, {"a": 1, "b": nil}}}},
		{"nested_arrays_and_maps", M{
			"matrix":  []any{[]any{1, nil, M{"x": []M{nil, {"y": true}}}}},
			"num":     json.Number("1234567890123456"),
			"float":   3.25,
			"persian": "سلام دوستان",
		}},
		{"typed_maps_slices_and_pointers", M{
			"strMap": map[string]string{"k": "v"},
			"intMap": map[string]int{"n": 42},
			"ints":   []int{1, 2, 3},
			"int64s": []int64{10, 20},
			"floats": []float64{1.5, 2.5},
			"bools":  []bool{true, false},
			"ptr":    &strVal,
			"nilPtr": nilStr,
		}},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got := JSON(Clone(tc.input))
			want := JSON(legacyClone(tc.input))
			if got != want {
				t.Fatalf("Clone mismatch:\n got:  %s\n want: %s", got, want)
			}
		})
	}
}

func FuzzCloneDifferential(f *testing.F) {
	seeds := []string{
		`{}`,
		`{"a":null,"b":[],"c":{}}`,
		`{"items":[null,{"x":1,"y":[true,false,"سلام"]}]}`,
		`{"n":9007199254740991,"f":1.5,"nested":{"deep":{"k":"v"}}}`,
	}
	for _, s := range seeds {
		f.Add(s)
	}
	f.Fuzz(func(t *testing.T, raw string) {
		var parsed any
		dec := json.NewDecoder(strings.NewReader(raw))
		dec.UseNumber()
		if err := dec.Decode(&parsed); err != nil {
			return
		}
		obj, ok := parsed.(map[string]any)
		if !ok {
			return
		}
		got := JSON(Clone(obj))
		want := JSON(legacyClone(obj))
		if got != want {
			t.Fatalf("Fuzz differential mismatch for %s:\n got:  %s\n want: %s", raw, got, want)
		}
	})
}
