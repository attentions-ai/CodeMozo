def tide_hour
  ENV["TIDE_HOUR"]  # => setting .env::TIDE_HOUR
end

def tide_name
  ENV.fetch("TIDE_NAME", "neap")  # => setting .env::TIDE_NAME
end

def tide_unset
  ENV["TIDE_UNSET"]
end
