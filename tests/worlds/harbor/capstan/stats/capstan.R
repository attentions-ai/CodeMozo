source("stats/helpers.R")  # => import stats/helpers.R

clamp <- function(turns) max(turns, 0)

wind <- function(turns, step) {
  done <- clamp(turns) + step(1)  # => call ::clamp
  summarise_turns(done)  # => call stats/helpers.R::summarise_turns
}

walk <- function(clamp) clamp(2)
