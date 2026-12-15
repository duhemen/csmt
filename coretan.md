$HOST_IP = "127.0.0.1"
$BASE = "https://${HOST_IP}:8443"

# Cetak respon mentah registrasi untuk melihat detailnya
$raw_reg = curl.exe -k -s -X POST "$BASE/api/v1/register" `
  -H "Content-Type: application/json" `
  -d '{\"email\":\"user1@csmt.local\",\"password\":\"RahasiaKuantum2026!\"}'

$raw_reg
