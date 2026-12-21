FROM python:3.12-slim AS wheels
ENV WHEEL_ONLY=1
RUN pip wheel --wheel-dir /wheels fastapi

FROM python:3.12-slim
ENV SIGNAL_MODE=night \
    SIGNAL_LAMPS=4
COPY --from=wheels /wheels /wheels
COPY app /app
# The module app.main is the file main.py of the folder /app, from the folder / that the command runs in.
# => runs app/main.py
CMD ["uvicorn", "app.main:app"]
