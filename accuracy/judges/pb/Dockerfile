# The PowerBuilder judge: a resolver written only for this test, with its own reader of .pbl
# libraries (pbl.py). It shares no code with CodeMozo. No PowerBuilder compiler runs.
# Build: docker build -t codemozo-judge-pb judges/pb
FROM python:3.12-slim
COPY judge.py pbl.py /judge/
ENTRYPOINT ["python3", "-I", "/judge/judge.py"]
