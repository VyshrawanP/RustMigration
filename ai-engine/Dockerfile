FROM python:3.12-slim

WORKDIR /app
RUN apt-get update && apt-get install -y curl build-essential && rm -rf /var/lib/apt/lists/*

COPY pyproject.toml ./
COPY rustify_ai ./rustify_ai
RUN pip install --no-cache-dir -e .

EXPOSE 8090
CMD ["uvicorn", "rustify_ai.main:app", "--host", "0.0.0.0", "--port", "8090"]
