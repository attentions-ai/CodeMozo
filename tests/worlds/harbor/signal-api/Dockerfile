FROM python:3.12-slim AS wheels
ENV WHEEL_ONLY=1
RUN pip wheel --wheel-dir /wheels fastapi

FROM python:3.12-slim
ENV SIGNAL_MODE=night \
    SIGNAL_LAMPS=4
COPY --from=wheels /wheels /wheels
COPY app /app
CMD ["uvicorn", "app.main:app"]
