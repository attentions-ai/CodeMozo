package main

import "os"

// The tide comes from the settings of the repository, one of them twice.
func tideHour() string {
	return os.Getenv("TIDE_HOUR")  // => setting .env::TIDE_HOUR
}

func tideName() string {
	name, found := os.LookupEnv("TIDE_NAME")  // => setting .env::TIDE_NAME
	if !found {
		return os.Getenv("TIDE_UNSET")
	}
	return name
}
