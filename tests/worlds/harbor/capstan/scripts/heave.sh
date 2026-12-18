#!/bin/bash
source scripts/common.sh  # => import scripts/common.sh

heave() {
  check_bars "$1"  # => call scripts/common.sh::check_bars
  echo "heave $1"
}

walk_round() {
  heave 2  # => call ::heave
  ls -l
}

walk_round  # => call ::walk_round
