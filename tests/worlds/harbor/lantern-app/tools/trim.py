import os

TOOL = os.getenv("TOOL_ONLY")  # => setting tools/.env::TOOL_ONLY
LEVEL = os.environ["LOG_LEVEL"]  # => setting .env::LOG_LEVEL; setting harbor-deploy:docker-compose.yml::lantern-app.LOG_LEVEL
