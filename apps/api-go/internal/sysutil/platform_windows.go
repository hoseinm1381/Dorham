//go:build windows

package sysutil

import (
	"unsafe"

	"golang.org/x/sys/windows"
)

// CPUUsage holds process user and system CPU time in microseconds.
type CPUUsage struct {
	User   int64
	System int64
}

// ProcessAlive reports whether the process with pid is still running.
func ProcessAlive(pid int) bool {
	h, e := windows.OpenProcess(windows.PROCESS_QUERY_LIMITED_INFORMATION, false, uint32(pid))
	if e != nil {
		return e == windows.ERROR_ACCESS_DENIED
	}
	defer windows.CloseHandle(h)
	var code uint32
	if windows.GetExitCodeProcess(h, &code) != nil {
		return true
	}
	return code == 259
}

// ProcessCPU returns current process user/system CPU time in microseconds.
func ProcessCPU() CPUUsage {
	var created, ended, kernel, user windows.Filetime
	if windows.GetProcessTimes(windows.CurrentProcess(), &created, &ended, &kernel, &user) != nil {
		return CPUUsage{}
	}
	micros := func(v windows.Filetime) int64 {
		return int64((uint64(v.HighDateTime)<<32 | uint64(v.LowDateTime)) / 10)
	}
	return CPUUsage{User: micros(user), System: micros(kernel)}
}

// ProcessRSS returns the current process resident set size in bytes.
func ProcessRSS() uint64 {
	type counters struct {
		Size, Faults                                                                    uint32
		Peak, Working, PeakPaged, Paged, PeakNonPaged, NonPaged, Pagefile, PeakPagefile uintptr
	}
	v := counters{}
	v.Size = uint32(unsafe.Sizeof(v))
	proc := windows.NewLazySystemDLL("psapi.dll").NewProc("GetProcessMemoryInfo")
	ok, _, _ := proc.Call(uintptr(windows.CurrentProcess()), uintptr(unsafe.Pointer(&v)), uintptr(v.Size))
	if ok == 0 {
		return 0
	}
	return uint64(v.Working)
}
