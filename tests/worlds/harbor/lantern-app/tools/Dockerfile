# The image of the trimming tool. Compose builds it from the top folder of the repository, so the
# paths that COPY takes start there, not in this folder.
FROM python:3.12-slim
WORKDIR /tool
COPY tools/trim.py tools/start.sh ./
# => runs tools/start.sh
ENTRYPOINT ["./start.sh"]
# The entry script gets this command and runs it.
# => runs tools/trim.py
CMD ["python", "trim.py"]
