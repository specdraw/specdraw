terraform {
  required_version = ">= 1.7"
  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 5.65"
    }
  }
}

provider "aws" {
  region = var.region
}

variable "region" {
  type    = string
  default = "us-east-1"
}

variable "environment" {
  type    = string
  default = "prod"
}

locals {
  database_dsn = "postgres://${aws_db_instance.primary.endpoint}/app"
}

module "vpc" {
  source = "terraform-aws-modules/vpc/aws"
  cidr   = "10.20.0.0/16"
}

resource "aws_cloudfront_distribution" "edge_cdn" {
  enabled = true
  origin {
    domain_name = aws_lb.edge_alb.dns_name
    origin_id   = "alb-origin"
  }
}

resource "aws_lb" "edge_alb" {
  name               = "specdraw-edge-alb"
  load_balancer_type = "application"
  subnets            = module.vpc.public_subnets
  security_groups    = [aws_security_group.api_sg.id]
}

resource "aws_security_group" "api_sg" {
  name   = "specdraw-api-sg"
  vpc_id = module.vpc.vpc_id

  ingress {
    from_port   = 443
    to_port     = 443
    protocol    = "tcp"
    cidr_blocks = ["0.0.0.0/0"]
  }
}

resource "aws_ecs_service" "api_gateway" {
  name            = "api-gateway"
  security_groups = [aws_security_group.api_sg.id]
  depends_on      = [aws_lb.edge_alb]

  environment {
    DATABASE_URL = local.database_dsn
    REDIS_URL    = aws_elasticache_cluster.session_cache.cache_nodes[0].address
    QUEUE_URL    = aws_sqs_queue.jobs.url
  }
}

resource "aws_lambda_function" "async_worker" {
  function_name = "async-worker"
  runtime       = "python3.12"
  depends_on    = [aws_sqs_queue.jobs]

  environment {
    DATABASE_URL = local.database_dsn
    ASSETS_S3    = aws_s3_bucket.assets.bucket
  }
}

resource "aws_db_instance" "primary" {
  identifier     = "prod-postgres"
  engine         = "postgres"
  instance_class = "db.r6g.large"

  lifecycle {
    prevent_destroy = true
  }
}

resource "aws_elasticache_cluster" "session_cache" {
  cluster_id = "prod-redis"
  engine     = "redis"
  node_type  = "cache.t4g.medium"
}

resource "aws_sqs_queue" "jobs" {
  name = "prod-jobs-queue"
}

resource "aws_s3_bucket" "assets" {
  bucket = "acme-prod-assets"
}

output "cdn_domain" {
  value = aws_cloudfront_distribution.edge_cdn.domain_name
}
