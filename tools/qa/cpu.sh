#!/bin/bash
# QA helper: average CPU (percent of one core), RSS and thread count of a process.
# Usage: tools/qa/cpu.sh PID [SECONDS=30]
pid=$1; secs=${2:-30}; hz=$(getconf CLK_TCK)
ticks() { awk '{print $14+$15}' "/proc/$pid/stat"; }
a=$(ticks); sleep "$secs"; b=$(ticks)
echo "cpu=$(python3 -c "print(round(($b-$a)/$hz/$secs*100,2))")% rss=$(awk '/VmRSS/{printf "%.0f MB",$2/1024}' "/proc/$pid/status") threads=$(ls "/proc/$pid/task" | wc -l)"
