package kit

import (
	"bytes"
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"regexp"
	"strconv"
	"strings"
	"time"
)

// M is the wire-compatible dynamic JSON object used at HTTP/Socket/SQL boundaries.
type M = map[string]any

// Rows is a slice of dynamic SQL result rows.
type Rows = []M

// UUIDPattern matches standard lowercase/uppercase v1-v8 UUID strings.
var UUIDPattern = regexp.MustCompile(`(?i)^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$`)

// APIError is a structured HTTP/Socket error recovered at handler and transaction boundaries.
type APIError struct {
	Status        int
	Code, Message string
}

func (e APIError) Error() string { return e.Code + ": " + e.Message }

// Fail panics with an APIError so active DB transactions roll back and HTTP/Socket boundaries convert it cleanly.
func Fail(status int, code, message string) {
	panic(APIError{Status: status, Code: code, Message: message})
}

// Check calls Fail when ok is false.
func Check(ok bool, status int, code, message string) {
	if !ok {
		Fail(status, code, message)
	}
}

func S(x any) string {
	if x == nil {
		return ""
	}
	switch v := x.(type) {
	case string:
		return v
	case []byte:
		return string(v)
	case json.Number:
		return string(v)
	default:
		return fmt.Sprint(v)
	}
}

func F(x any) float64 {
	switch v := x.(type) {
	case float64:
		return v
	case float32:
		return float64(v)
	case int:
		return float64(v)
	case int64:
		return float64(v)
	case int32:
		return float64(v)
	case uint64:
		return float64(v)
	case json.Number:
		f, _ := v.Float64()
		return f
	case bool:
		if v {
			return 1
		}
		return 0
	default:
		f, _ := strconv.ParseFloat(S(x), 64)
		return f
	}
}

func N(x any) int64 { return int64(F(x)) }

func B(x any) bool {
	switch v := x.(type) {
	case nil:
		return false
	case bool:
		return v
	case string:
		return v != ""
	default:
		return F(x) != 0
	}
}

func Obj(x any) M {
	if v, ok := x.(map[string]any); ok && v != nil {
		return v
	}
	return M{}
}

func Arr(x any) []any {
	switch v := x.(type) {
	case []any:
		if v != nil {
			return v
		}
	case []M:
		a := make([]any, len(v))
		for i := range v {
			a[i] = v[i]
		}
		return a
	case []string:
		a := make([]any, len(v))
		for i := range v {
			a[i] = v[i]
		}
		return a
	}
	return []any{}
}

func Str(m M, k string) string { return S(m[k]) }
func Num(m M, k string) int64  { return N(m[k]) }
func Bool(m M, k string) bool  { return B(m[k]) }
func Now() int64               { return time.Now().UnixMilli() }

func ID() string {
	b := make([]byte, 16)
	if _, e := rand.Read(b); e != nil {
		panic(e)
	}
	b[6] = (b[6] & 15) | 64
	b[8] = (b[8] & 63) | 128
	return fmt.Sprintf("%x-%x-%x-%x-%x", b[:4], b[4:6], b[6:8], b[8:10], b[10:])
}

func Token() string {
	b := make([]byte, 32)
	if _, e := rand.Read(b); e != nil {
		panic(e)
	}
	return base64.RawURLEncoding.EncodeToString(b)
}

func Hash(s string) string {
	b := sha256.Sum256([]byte(s))
	return hex.EncodeToString(b[:])
}

func Equal(a, b string) bool {
	return subtle.ConstantTimeCompare([]byte(Hash(a)), []byte(Hash(b))) == 1
}

func JSON(x any) string {
	var b bytes.Buffer
	e := json.NewEncoder(&b)
	e.SetEscapeHTML(false)
	if err := e.Encode(x); err != nil {
		panic(err)
	}
	return strings.TrimSuffix(b.String(), "\n")
}

func Parse(s string) any {
	var v any
	d := json.NewDecoder(strings.NewReader(s))
	d.UseNumber()
	if err := d.Decode(&v); err != nil {
		panic(err)
	}
	return v
}

// Clone returns a deep copy of m whose JSON serialization matches Obj(Parse(JSON(m)))
// while avoiding JSON round-trip overhead for common wire shapes.
//
// Contract:
//   - Top-level Clone(nil) returns a non-nil empty M{} (matching legacy Obj(Parse(JSON(nil)))).
//   - Nested nil maps, nil slices, and nil pointers remain nil (serialized as JSON null),
//     distinct from non-nil empty maps ({}) and non-nil empty slices ([]).
//   - Fast paths handle immutable scalars (nil, bool, string, integer/float types, json.Number),
//     M, []any, []M, common primitive slices ([]string, []int, []int64, []float64, []bool, []byte),
//     and common typed maps (map[string]string, map[string]int, map[string]int64, map[string]bool).
//   - Any other type falls back to Parse(JSON(v)) to guarantee mutation isolation and exact
//     JSON equivalence without maintaining a generic reflection cloner.
func Clone(m M) M {
	if m == nil {
		return M{}
	}
	out := make(M, len(m))
	for k, v := range m {
		out[k] = cloneValue(v)
	}
	return out
}

func cloneValue(v any) any {
	switch x := v.(type) {
	case nil, bool, string,
		int, int8, int16, int32, int64,
		uint, uint8, uint16, uint32, uint64,
		float32, float64, json.Number:
		return x
	case M:
		if x == nil {
			return nil
		}
		return Clone(x)
	case []any:
		if x == nil {
			return nil
		}
		cp := make([]any, len(x))
		for i, item := range x {
			cp[i] = cloneValue(item)
		}
		return cp
	case []M:
		if x == nil {
			return nil
		}
		cp := make([]any, len(x))
		for i, item := range x {
			if item == nil {
				cp[i] = nil
			} else {
				cp[i] = Clone(item)
			}
		}
		return cp
	case []string:
		if x == nil {
			return nil
		}
		cp := make([]string, len(x))
		copy(cp, x)
		return cp
	case []int:
		if x == nil {
			return nil
		}
		cp := make([]int, len(x))
		copy(cp, x)
		return cp
	case []int64:
		if x == nil {
			return nil
		}
		cp := make([]int64, len(x))
		copy(cp, x)
		return cp
	case []float64:
		if x == nil {
			return nil
		}
		cp := make([]float64, len(x))
		copy(cp, x)
		return cp
	case []bool:
		if x == nil {
			return nil
		}
		cp := make([]bool, len(x))
		copy(cp, x)
		return cp
	case []byte:
		if x == nil {
			return nil
		}
		cp := make([]byte, len(x))
		copy(cp, x)
		return cp
	case map[string]string:
		if x == nil {
			return nil
		}
		cp := make(map[string]string, len(x))
		for k, val := range x {
			cp[k] = val
		}
		return cp
	case map[string]int:
		if x == nil {
			return nil
		}
		cp := make(map[string]int, len(x))
		for k, val := range x {
			cp[k] = val
		}
		return cp
	case map[string]int64:
		if x == nil {
			return nil
		}
		cp := make(map[string]int64, len(x))
		for k, val := range x {
			cp[k] = val
		}
		return cp
	case map[string]bool:
		if x == nil {
			return nil
		}
		cp := make(map[string]bool, len(x))
		for k, val := range x {
			cp[k] = val
		}
		return cp
	default:
		// Safe fallback guarantees deep-copy isolation and legacy JSON parity
		// for pointers, structs with mutable fields, and uncommon container types.
		return Parse(JSON(x))
	}
}

func Merge(ms ...M) M {
	m := M{}
	for _, v := range ms {
		for k, x := range v {
			m[k] = x
		}
	}
	return m
}

func Strings(v any) []string {
	out := []string{}
	for _, x := range Arr(v) {
		out = append(out, S(x))
	}
	return out
}

func Contains(a []string, v string) bool {
	for _, x := range a {
		if x == v {
			return true
		}
	}
	return false
}

// TextLen counts UTF-16 code units with zero heap allocations to match JavaScript string.length.
func TextLen(s string) int {
	n := 0
	for _, r := range s {
		if r >= 0x10000 && r <= 0x10FFFF {
			n += 2
		} else {
			n++
		}
	}
	return n
}

func Optional(m M, key string, def any) any {
	if v, ok := m[key]; ok {
		return v
	}
	return def
}

// RecoverError converts a recovered panic value into a client-safe APIError.
func RecoverError(v any) APIError {
	switch e := v.(type) {
	case APIError:
		return e
	case *APIError:
		return *e
	case error:
		s := e.Error()
		if strings.Contains(s, "SQLITE_FULL") {
			return APIError{Status: 507, Code: "STORAGE_FULL", Message: "Storage is full. Contact the instance administrator."}
		}
		if strings.Contains(s, "constraint") || strings.Contains(s, "CONSTRAINT") || strings.Contains(s, "SQLSTATE 23505") {
			return APIError{Status: 409, Code: "CONFLICT", Message: "The record already exists or changed. Refresh and retry."}
		}
	}
	return APIError{Status: 500, Code: "INTERNAL", Message: "The request could not be completed."}
}
