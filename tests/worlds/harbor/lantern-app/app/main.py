import os

LEVEL = os.getenv("LOG_LEVEL", "info")  # => setting .env::LOG_LEVEL; setting harbor-deploy:docker-compose.yml::lantern-app.LOG_LEVEL
COLOR = os.environ["BEACON_COLOR"]
NIGHT = os.environ.get("NIGHT_MODE")
SMALL = os.getenv("glow_level")
TOOL = os.getenv("TOOL_ONLY")
WICK = os.getenv("LANTERN_WICK")  # => setting k8s/lantern.yaml::lantern.LANTERN_WICK


def glow():
    return int(os.environ.get("GLOW_LEVEL", "3"))  # => setting .env::GLOW_LEVEL; setting harbor-deploy:lantern.env::GLOW_LEVEL
