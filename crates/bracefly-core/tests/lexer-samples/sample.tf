# A made-up file.
terraform {
  required_version = ">= 1.5"
}

variable "region" {
  type    = string
  default = "eu-central-1"
}

/* A block
   comment. */
resource "aws_instance" "web" {
  count         = var.enabled ? 1 : 0
  ami           = data.aws_ami.ubuntu.id
  instance_type = "t3.${var.size}"
  tags = {
    Name        = "web-${count.index + 1}-${lookup(var.names, "a", "b")}"
    "Cost Center" = 42
    Enabled     = true
  }

  user_data = <<-EOF
    #!/bin/bash
    echo "Hello ${var.name}"
    EOF

  dynamic "ingress" {
    for_each = [for port in var.ports : port if port > 1024]
    content {
      from_port = ingress.value // the port
      protocol  = null
    }
  }
}

locals {
  names = { for k, v in var.map : upper(k) => v... }
  text  = "%{ if var.on }yes\n%{ endif }"
}

output "ip" { value = aws_instance.web[0].public_ip }
