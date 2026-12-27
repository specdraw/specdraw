-- MySQL / MariaDB E-Commerce Core Schema (Golden SQL Fixture)
-- Demonstrates: backtick quoting, AUTO_INCREMENT, UNSIGNED, ENUM, inline COMMENT,
-- table-level FOREIGN KEY / UNIQUE KEY, shared-PK 1:1 profile, and M:N order_items.

CREATE TABLE `customers` (
  `id` BIGINT UNSIGNED NOT NULL AUTO_INCREMENT,
  `email` VARCHAR(191) NOT NULL COMMENT 'Primary login email',
  `full_name` VARCHAR(120) NOT NULL,
  `tier` ENUM('standard','vip','enterprise') NOT NULL DEFAULT 'standard',
  `created_at` DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_customers_email` (`email`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COMMENT='Registered storefront accounts';

CREATE TABLE `customer_profiles` (
  `customer_id` BIGINT UNSIGNED NOT NULL,
  `phone` VARCHAR(32) NULL,
  `locale` VARCHAR(16) NOT NULL DEFAULT 'en-US',
  PRIMARY KEY (`customer_id`),
  CONSTRAINT `fk_profile_customer`
    FOREIGN KEY (`customer_id`) REFERENCES `customers` (`id`) ON DELETE CASCADE
) ENGINE=InnoDB COMMENT='1:1 extended account profile';

CREATE TABLE `orders` (
  `id` BIGINT UNSIGNED NOT NULL AUTO_INCREMENT,
  `customer_id` BIGINT UNSIGNED NOT NULL,
  `status` ENUM('pending','paid','shipped','cancelled') NOT NULL DEFAULT 'pending',
  `total_amount` DECIMAL(12, 2) NOT NULL,
  `placed_at` DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
  PRIMARY KEY (`id`),
  KEY `idx_orders_customer` (`customer_id`),
  CONSTRAINT `fk_orders_customer`
    FOREIGN KEY (`customer_id`) REFERENCES `customers` (`id`)
) ENGINE=InnoDB COMMENT='Customer purchase orders';

CREATE TABLE `products` (
  `id` BIGINT UNSIGNED NOT NULL AUTO_INCREMENT,
  `sku` VARCHAR(64) NOT NULL,
  `title` VARCHAR(160) NOT NULL,
  `unit_price` DECIMAL(10, 2) NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uq_products_sku` (`sku`)
) ENGINE=InnoDB COMMENT='Catalog items';

CREATE TABLE `order_items` (
  `order_id` BIGINT UNSIGNED NOT NULL,
  `product_id` BIGINT UNSIGNED NOT NULL,
  `quantity` INT UNSIGNED NOT NULL DEFAULT 1,
  `line_total` DECIMAL(12, 2) NOT NULL,
  PRIMARY KEY (`order_id`, `product_id`),
  CONSTRAINT `fk_items_order`
    FOREIGN KEY (`order_id`) REFERENCES `orders` (`id`) ON DELETE CASCADE,
  CONSTRAINT `fk_items_product`
    FOREIGN KEY (`product_id`) REFERENCES `products` (`id`)
) ENGINE=InnoDB;
