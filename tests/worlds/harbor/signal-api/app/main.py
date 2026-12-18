import os

COLOR = os.environ["BEACON_COLOR"]  # => setting .env::BEACON_COLOR
PORT = int(os.getenv("PORT", "8000"))  # => setting harbor-deploy:docker-compose.yml::signal-api.PORT
