f (x:xs) a = a + x >>= \fax -> f xs fax ; f [] a = pure a
