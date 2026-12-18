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

// A helper that reads the setting its caller names. The caller reads that setting.
func mustEnv(target *string, key string) {
	*target = os.Getenv(key)
}

// A helper of the helper
func tideSetting(name string) string {
	var value string
	mustEnv(&value, name)  // => call ::mustEnv
	return value
}

func tideDepth() (string, string) {
	var depth string
	mustEnv(&depth, "TIDE_DEPTH")  // => call ::mustEnv; setting .env::TIDE_DEPTH
	return depth, tideSetting("TIDE_SWELL")  // => call ::tideSetting; setting .env::TIDE_SWELL
}

// A name that is not a parameter brings nothing from the callers.
func tideDrift(unused string) string {
	key := "TIDE_DRIFT"
	return os.Getenv(key)
}

func tideCalm() string {
	return tideDrift("TIDE_SWELL")  // => call ::tideDrift
}
