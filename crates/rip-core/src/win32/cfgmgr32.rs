use std::mem::size_of;

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    ALLOC_LOG_CONF, BASIC_LOG_CONF, CM_Free_Log_Conf_Handle, CM_Free_Res_Des_Handle,
    CM_Get_First_Log_Conf, CM_Get_Next_Res_Des, CM_Get_Res_Des_Data, CM_Get_Res_Des_Data_Size,
    CM_LOG_CONF, CR_ACCESS_DENIED, CR_NO_MORE_LOG_CONF, CR_NO_MORE_RES_DES, CR_SUCCESS,
    FILTERED_LOG_CONF, IRQ_DES_64, ResType_IRQ,
};

struct OwnedLogConf(usize);

impl Drop for OwnedLogConf {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                let _ = CM_Free_Log_Conf_Handle(self.0);
            }
        }
    }
}

struct OwnedResDes(usize);

impl Drop for OwnedResDes {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                let _ = CM_Free_Res_Des_Handle(self.0);
            }
        }
    }
}

pub enum IrqQueryResult {
    /// Device has one or more IRQ resources assigned.
    Found(Vec<i64>),
    /// Device has no IRQ resources.
    None,
    /// `CM_Get_First_Log_Conf` returned `CR_ACCESS_DENIED` (needs elevation).
    AccessDenied,
}

/// Inspect a PnP devnode's logical configurations (Allocated, Filtered, Basic) and return all
/// assigned IRQ lanes. Negative numbers follow Device Manager's convention for MSI/MSI-X vectors.
pub fn query_devnode_irqs(dev_inst: u32) -> IrqQueryResult {
    let conf_types: [CM_LOG_CONF; 3] = [ALLOC_LOG_CONF, FILTERED_LOG_CONF, BASIC_LOG_CONF];
    let mut saw_access_denied = false;

    for conf_type in conf_types {
        let mut log_conf: usize = 0;
        let cr = unsafe { CM_Get_First_Log_Conf(Some(&mut log_conf), dev_inst, conf_type) };
        if cr == CR_ACCESS_DENIED {
            saw_access_denied = true;
            continue;
        }
        if cr != CR_SUCCESS || log_conf == 0 {
            continue;
        }
        let _guard = OwnedLogConf(log_conf);
        let irqs = collect_irqs_from_log_conf(log_conf);
        if !irqs.is_empty() {
            return IrqQueryResult::Found(irqs);
        }
    }

    if saw_access_denied {
        IrqQueryResult::AccessDenied
    } else {
        IrqQueryResult::None
    }
}

fn collect_irqs_from_log_conf(log_conf: usize) -> Vec<i64> {
    let mut result = Vec::new();
    let mut next_res: usize = 0;
    let first_cr = unsafe { CM_Get_Next_Res_Des(&mut next_res, log_conf, ResType_IRQ, None, 0) };
    if first_cr != CR_SUCCESS || next_res == 0 {
        return result;
    }

    let mut current = OwnedResDes(next_res);
    loop {
        if let Some(alloc_num) = read_irq_alloc_num(current.0) {
            let signed = if alloc_num > 0x8000_0000 {
                -(0x1_0000_0000i64 - alloc_num as i64)
            } else {
                alloc_num as i64
            };
            result.push(signed);
        }

        let mut following: usize = 0;
        let cr = unsafe { CM_Get_Next_Res_Des(&mut following, current.0, ResType_IRQ, None, 0) };
        if cr == CR_NO_MORE_RES_DES || cr == CR_NO_MORE_LOG_CONF || cr != CR_SUCCESS || following == 0
        {
            break;
        }
        current = OwnedResDes(following);
    }

    result
}

fn read_irq_alloc_num(res_des: usize) -> Option<u32> {
    let mut data_size: u32 = 0;
    let cr = unsafe { CM_Get_Res_Des_Data_Size(&mut data_size, res_des, 0) };
    if cr != CR_SUCCESS || (data_size as usize) < size_of::<IRQ_DES_64>() {
        return None;
    }

    let mut buf = vec![0u8; data_size as usize];
    let cr = unsafe { CM_Get_Res_Des_Data(res_des, buf.as_mut_ptr().cast(), data_size, 0) };
    if cr != CR_SUCCESS {
        return None;
    }

    let irq_des = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast::<IRQ_DES_64>()) };
    Some(irq_des.IRQD_Alloc_Num)
}
