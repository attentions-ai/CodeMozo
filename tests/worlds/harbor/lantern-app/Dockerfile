# The image of the lantern. Its code is copied to /srv, and the commands name it there.
FROM python:3.12-slim AS tidy
WORKDIR /work
COPY tools tools
# A step of the build runs a script of the repository.
# => runs tools/trim.py
RUN python tools/trim.py --check
# A stage that is not the last one runs when it is the one asked for.
# => runs tools/trim.py
CMD ["python", "tools/trim.py"]

FROM python:3.12-slim
ARG HOME_DIR=/srv
WORKDIR $HOME_DIR
COPY app app
RUN pip install --no-cache-dir fastapi
# trim.py is in the folder tools, which this stage never copies. A name alone is no proof.
# ??
RUN python trim.py
# After `cd`, the folder is not the one of WORKDIR, and a tool that the image brings is no file of the code.
RUN cd /tmp && python trim.py && python /usr/local/bin/trim.py
# The words of the shell around the program are not the program.
# => runs app/main.py
CMD exec python -u app/main.py --port 8000
