terraform {
  required_version = ">= 1.7"
  required_providers {
    google = {
      source  = "hashicorp/google"
      version = "~> 6.0"
    }
  }
}

provider "google" {
  project = var.project_id
  region  = "us-central1"
}

variable "project_id" {
  type = string
}

resource "google_compute_global_forwarding_rule" "https_edge" {
  name   = "edge-https"
  target = google_cloud_run_v2_service.api.uri
}

resource "google_compute_network" "vpc_main" {
  name = "prod-vpc"
}

resource "google_compute_firewall" "allow_https" {
  name          = "allow-https"
  network       = google_compute_network.vpc_main.id
  direction     = "INGRESS"
  source_ranges = ["0.0.0.0/0"]

  allow {
    protocol = "tcp"
    ports    = ["443"]
  }
}

resource "google_cloud_run_v2_service" "api" {
  name     = "core-api"
  location = "us-central1"
  network  = google_compute_network.vpc_main.id

  env {
    SQL_CONN = google_sql_database_instance.ledger.connection_name
    TOPIC    = google_pubsub_topic.events.id
    BUCKET   = google_storage_bucket.exports.name
  }
}

resource "google_sql_database_instance" "ledger" {
  name             = "prod-ledger-pg"
  database_version = "POSTGRES_16"

  lifecycle {
    prevent_destroy = true
  }
}

resource "google_pubsub_topic" "events" {
  name = "domain-events"
}

resource "google_storage_bucket" "exports" {
  name     = "acme-gcp-exports"
  location = "US"
}

output "api_url" {
  value = google_cloud_run_v2_service.api.uri
}
