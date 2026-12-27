package backend

import (
	"fmt"

	"dorham.local/backend/internal/kit"
)

func safePanicSummary(v any) string {
	switch e := v.(type) {
	case APIError:
		return e.Code
	case *APIError:
		if e != nil {
			return e.Code
		}
	}
	return fmt.Sprintf("%T", v)
}

type M = kit.M
type Rows = kit.Rows
type APIError = kit.APIError

func Fail(status int, code, message string)           { kit.Fail(status, code, message) }
func Check(ok bool, status int, code, message string) { kit.Check(ok, status, code, message) }
func S(x any) string                                  { return kit.S(x) }
func F(x any) float64                                 { return kit.F(x) }
func N(x any) int64                                   { return kit.N(x) }
func B(x any) bool                                    { return kit.B(x) }
func Obj(x any) M                                     { return kit.Obj(x) }
func Arr(x any) []any                                 { return kit.Arr(x) }
func Str(m M, k string) string                        { return kit.Str(m, k) }
func Num(m M, k string) int64                         { return kit.Num(m, k) }
func Bool(m M, k string) bool                         { return kit.Bool(m, k) }
func Now() int64                                      { return kit.Now() }
func ID() string                                      { return kit.ID() }
func Token() string                                   { return kit.Token() }
func Hash(s string) string                            { return kit.Hash(s) }
func Equal(a, b string) bool                          { return kit.Equal(a, b) }
func JSON(x any) string                               { return kit.JSON(x) }
func Parse(s string) any                              { return kit.Parse(s) }
func Clone(m M) M                                     { return kit.Clone(m) }
func Merge(ms ...M) M                                 { return kit.Merge(ms...) }
func Strings(v any) []string                          { return kit.Strings(v) }
func Contains(a []string, v string) bool              { return kit.Contains(a, v) }
func TextLen(s string) int                            { return kit.TextLen(s) }
func Optional(m M, key string, def any) any           { return kit.Optional(m, key, def) }
func RecoverError(v any) APIError                     { return kit.RecoverError(v) }
