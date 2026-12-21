import os

TOOL = os.getenv("TOOL_ONLY")  # => setting tools/.env::TOOL_ONLY; setting harbor-deploy:docker-compose.yml::lantern-trim.TOOL_ONLY
LEVEL = os.environ["LOG_LEVEL"]  # => setting .env::LOG_LEVEL; setting harbor-deploy:docker-compose.yml::lantern-app.LOG_LEVEL


def trim(level):
    return level.strip()


def shorten(level):
    return trim(level)[:4]  # => call ::trim


SHORT = shorten(LEVEL)  # => call ::shorten; ref ::LEVEL

if __name__ == "__main__":
    print(trim(LEVEL))  # => call ::trim; ref ::LEVEL
